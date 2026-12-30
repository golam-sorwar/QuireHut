//! Reads a Word file for a note. Editing keeps every paragraph it can't write again locked. A note only wants the
//! words, so this looks through bookmarks, content controls and suggested changes, and names what it left out.
use super::{
    flow::{too_long, Flow},
    format,
    lists::{List, Lists},
    privacy::{Hidden, Styles},
    rich::Piece,
    Node, Result, W,
};
use crate::builtin::{
    docx::math,
    pack::{tree, Pack, Rels, Step},
    symbols,
};
use ff_core::FfError;
use std::collections::HashMap;

/// Longest text of the document itself, as in the editor.
const MAIN: usize = 12 << 20;
/// Longest footnote. The end of a longer one is left out, and the preview says so.
const NOTE: usize = 4_096;

/// What a style says about the words that have it.
#[derive(Default)]
struct Look {
    name: String,
    parent: Option<String>,
    level: Option<u8>,
    list: Option<(u32, Option<u8>)>,
    bold: Option<bool>,
    italic: Option<bool>,
}
fn number<T: std::str::FromStr>(n: Node<'_, '_>, path: &str) -> Option<T> {
    n.path(path)?.at("val")?.parse().ok()
}
fn looks(xml: &str) -> Result<HashMap<String, Look>> {
    let doc = tree(xml)?;
    let all = doc.root_element().kids("style").take(20_000);
    Ok(all
        .filter_map(|s| {
            let look = Look {
                name: s.kid("name")?.at("val")?.to_ascii_lowercase(),
                parent: s.kid("basedOn").and_then(|b| b.at("val")).map(str::to_owned),
                level: number(s, "pPr/outlineLvl"),
                list: number(s, "pPr/numPr/numId").map(|id| (id, number(s, "pPr/numPr/ilvl"))),
                bold: s.kid("rPr").and_then(|r| r.flag("b")),
                italic: s.kid("rPr").and_then(|r| r.flag("i")),
            };
            Some((s.at("styleId")?.to_owned(), look))
        })
        .collect())
}

struct Reader<'p, 'b> {
    flow: Flow,
    pack: &'p mut Pack<'b>,
    rels: Rels,
    looks: HashMap<String, Look>,
    lists: Lists,
    hidden: Hidden,
    /// Footnotes and endnotes by their number, and whether the end of one is missing. Endnotes have `true`.
    notes: HashMap<(bool, i64), (String, bool)>,
    /// Text boxes that stand in the paragraph being read. They follow it.
    boxes: Vec<roxmltree::NodeId>,
}

pub(crate) fn word(bytes: &[u8]) -> Result<Flow> {
    let missing = || FfError::damaged("the document has no text part");
    let mut pack = Pack::open(bytes)?;
    let main = pack
        .rels("")
        .into_values()
        .find(|r| r.kind == "officeDocument" && !r.outside)
        .map_or("word/document.xml".to_owned(), |r| r.target);
    let text = pack.text(&main).ok_or_else(missing)?;
    if text.len() > MAIN {
        return Err(too_long());
    }
    let doc = tree(&text)?;
    let body = doc.root_element().kid("body").ok_or_else(missing)?;
    if body.tag_name().namespace() != Some(W) {
        return Err(FfError::invalid(
            "This kind of Word file can't be read here. Open it in its program and save it as an ordinary Word document first.",
        ));
    }
    let rels = pack.rels(&main);
    let mut part = |kind: &str| {
        let target = rels.values().find(|r| r.kind == kind && !r.outside)?;
        pack.text(&target.target)
    };
    let (sheet, numbers) = (part("styles"), part("numbering"));
    let mut feet = vec![];
    for (end, kind) in [(false, "footnotes"), (true, "endnotes")] {
        feet.extend(part(kind).map(|text| (end, text)));
    }
    let mut parts = vec![];
    parts.extend(sheet.clone().map(|s| ("word/styles.xml".to_owned(), s.into_bytes())));
    parts.extend(numbers.map(|s| ("word/numbering.xml".to_owned(), s.into_bytes())));
    let styles = Styles::read(&parts)?;
    let mut notes = HashMap::new();
    for (end, text) in &feet {
        let doc = tree(text)?;
        let hidden = styles.hidden(doc.root_element());
        for n in doc.root_element().children().filter(|n| n.is_element()).take(20_000) {
            if let (Some(id), None) = (n.whole("id"), n.at("type")) {
                let mut words = String::new();
                for t in n.descendants().filter(|t| t.is("t") || t.is("p")) {
                    if t.is("p") {
                        words.push(' ');
                    } else if !hidden.contains(t) {
                        words.push_str(t.text().unwrap_or_default());
                    }
                }
                let words = words.trim();
                let kept = words
                    .char_indices()
                    .nth(NOTE)
                    .map(|(at, _)| format!("{}…", &words[..at]));
                let cut = kept.is_some();
                notes.insert((*end, id), (kept.unwrap_or_else(|| words.to_owned()), cut));
            }
        }
    }
    let mut reader = Reader {
        flow: Flow::default(),
        looks: sheet.map(|s| looks(&s)).transpose()?.unwrap_or_default(),
        lists: Lists::read(&parts)?,
        hidden: styles.hidden(doc.root_element()),
        rels,
        pack: &mut pack,
        notes,
        boxes: vec![],
    };
    reader.blocks(body)?;
    reader.around();
    Ok(reader.flow)
}

/// Of two ways to say the same, the newer one is read when it holds words or a picture, and the older one otherwise.
fn chosen<'a, 'i>(n: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    let useful = |c: &Node<'a, 'i>| {
        c.descendants()
            .any(|d| d.is("blip") || d.is("txbxContent") || d.is("t"))
    };
    let choice = n.kid("Choice").filter(useful);
    choice.or_else(|| n.kid("Fallback")).or_else(|| n.kid("Choice"))
}

impl Reader<'_, '_> {
    /// Headers, footers and other things around the text.
    fn around(&mut self) {
        let edges: Vec<String> = self
            .rels
            .values()
            .filter(|r| matches!(r.kind.as_str(), "header" | "footer") && !r.outside)
            .map(|r| r.target.clone())
            .take(20)
            .collect();
        let words = |t: String| tree(&t).is_ok_and(|d| d.descendants().any(|n| n.is("t") && n.text().is_some()));
        if edges.iter().any(|e| self.pack.text(e).is_some_and(words)) {
            self.flow.left.add("headers and footers");
        }
    }
    fn blocks(&mut self, parent: Node<'_, '_>) -> Result<()> {
        for n in parent.children().filter(|n| n.is_element()) {
            if self.hidden.contains(n) {
                self.flow.left.add("hidden text");
                continue;
            }
            match n.tag_name().name() {
                "p" => self.paragraph(n)?,
                "tbl" => self.table(n)?,
                "sdt" => {
                    let gallery = n.path("sdtPr/docPartObj/docPartGallery").and_then(|g| g.at("val"));
                    if gallery == Some("Table of Contents") {
                        self.flow.left.add("the list of contents");
                    } else if let Some(inside) = n.kid("sdtContent") {
                        self.blocks(inside)?;
                    }
                }
                "del" | "moveFrom" => self.flow.left.add("words that a suggestion removes"),
                "altChunk" => self.flow.left.add("an embedded document"),
                "AlternateContent" => {
                    if let Some(n) = chosen(n) {
                        self.blocks(n)?;
                    }
                }
                "ins" | "moveTo" | "customXml" | "smartTag" => self.blocks(n)?,
                _ => {}
            }
        }
        Ok(())
    }
    /// The first answer that a style or one it is based on gives.
    fn style<T>(&self, name: &str, ask: impl Fn(&Look) -> Option<T>) -> Option<T> {
        let mut now = self.looks.get(name);
        for _ in 0..20 {
            let look = now?;
            if let Some(found) = ask(look) {
                return Some(found);
            }
            now = look.parent.as_ref().and_then(|p| self.looks.get(p));
        }
        None
    }
    fn heading(&self, p: Node<'_, '_>) -> Option<u8> {
        let level = |v: u8| (v < 9).then_some(v + 1);
        if let Some(own) = number(p, "pPr/outlineLvl") {
            return level(own);
        }
        let named = |l: &Look| match l.name.as_str() {
            "title" => Some(Some(1)),
            name => {
                let named = name.strip_prefix("heading ").and_then(|n| n.parse().ok());
                named.map(Some).or_else(|| l.level.map(level))
            }
        };
        match p.path("pPr/pStyle").and_then(|s| s.at("val")) {
            Some(name) if self.looks.contains_key(name) => self.style(name, named).flatten(),
            _ => format::heading(p),
        }
    }
    fn list(&self, p: Node<'_, '_>) -> Option<List> {
        if p.path("pPr/numPr/numId").is_some() {
            return self.lists.get(p);
        }
        let name = p.path("pPr/pStyle")?.at("val")?;
        match self.style(name, |l| l.list) {
            Some((0, _)) => None,
            Some((id, level)) => {
                let level = number(p, "pPr/numPr/ilvl").or(level).unwrap_or(0);
                Some(self.lists.entry(id, level.min(8)))
            }
            None => self.lists.get(p),
        }
    }
    fn paragraph(&mut self, p: Node<'_, '_>) -> Result<()> {
        let named = p.path("pPr/pStyle").and_then(|s| s.at("val"));
        let contents = |l: &Look| Some(l.name.starts_with("toc ") && l.name != "toc heading");
        if named.and_then(|n| self.style(n, contents)) == Some(true) {
            self.flow.left.add("the list of contents");
            return Ok(());
        }
        let mut runs = vec![];
        self.inline(p, None, &mut runs)?;
        let list = self.list(p);
        self.flow.push(runs, self.heading(p), list);
        for id in std::mem::take(&mut self.boxes) {
            if let Some(inside) = p.document().get_node(id) {
                self.blocks(inside)?;
            }
        }
        Ok(())
    }
    fn inline(&mut self, parent: Node<'_, '_>, link: Option<&str>, out: &mut Vec<Piece>) -> Result<()> {
        for n in parent.children().filter(|n| n.is_element()) {
            if self.hidden.contains(n) {
                self.flow.left.add("hidden text");
                continue;
            }
            match n.tag_name().name() {
                "r" => self.run(n, link, out)?,
                "hyperlink" => {
                    let to = n.rel("id").and_then(|id| self.rels.get(id)).filter(|r| r.outside);
                    let to = to.map(|r| r.target.clone());
                    self.inline(n, to.as_deref(), out)?;
                }
                "del" | "moveFrom" => self.flow.left.add("words that a suggestion removes"),
                "sdt" => {
                    if let Some(inside) = n.kid("sdtContent") {
                        self.inline(inside, link, out)?;
                    }
                }
                "oMath" | "oMathPara" => {
                    let text = math(n, 0);
                    self.flow.say(
                        out,
                        Piece {
                            text,
                            ..Default::default()
                        },
                    )?;
                }
                "AlternateContent" => {
                    if let Some(n) = chosen(n) {
                        self.inline(n, link, out)?;
                    }
                }
                "ins" | "moveTo" | "customXml" | "smartTag" | "fldSimple" | "dir" | "bdo" => {
                    self.inline(n, link, out)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn run(&mut self, r: Node<'_, '_>, link: Option<&str>, out: &mut Vec<Piece>) -> Result<()> {
        let mut look = format::read(r).unwrap_or_default();
        if let Some(name) = r.path("rPr/rStyle").and_then(|s| s.at("val")) {
            look.bold = look.bold.or_else(|| self.style(name, |l| l.bold));
            look.italic = look.italic.or_else(|| self.style(name, |l| l.italic));
        }
        let piece = |text: String| Piece {
            text,
            format: Some(look.clone()),
            link: link.map(str::to_owned),
            ..Default::default()
        };
        let mut text = String::new();
        for n in r.children().filter(|n| n.is_element()) {
            match n.tag_name().name() {
                "t" => text.push_str(n.text().unwrap_or_default()),
                "tab" => text.push('\t'),
                "br" if n.at("type").is_none_or(|t| t == "textWrapping") => text.push('\n'),
                "cr" => text.push('\n'),
                "noBreakHyphen" => text.push('\u{2011}'),
                "sym" => {
                    let c = n.at("char").and_then(|c| u32::from_str_radix(c, 16).ok());
                    if let Some(c) = c.and_then(char::from_u32) {
                        text.push_str(&symbols::sign(n.at("font").unwrap_or(""), &c.to_string()));
                    }
                }
                "commentReference" => self.flow.left.add("comments"),
                name @ ("footnoteReference" | "endnoteReference") => {
                    let note = n
                        .whole("id")
                        .and_then(|id| self.notes.get(&(name == "endnoteReference", id)));
                    if let Some((note, cut)) = note.filter(|n| !n.0.is_empty()).cloned() {
                        if cut {
                            self.flow.left.add("the end of notes with more than 4,096 letters");
                        }
                        self.flow.say(out, piece(std::mem::take(&mut text)))?;
                        let reference = Piece {
                            footnote: Some(note),
                            ..piece(String::new())
                        };
                        self.flow.say(out, reference)?;
                    }
                }
                "drawing" | "pict" | "object" | "AlternateContent" => {
                    self.flow.say(out, piece(std::mem::take(&mut text)))?;
                    let had = (self.flow.shots.len(), self.boxes.len());
                    let label = n.descendants().find(|d| d.is("docPr")).and_then(|d| d.at("descr"));
                    self.drawing(n, label.unwrap_or(""), link, out)?;
                    if had == (self.flow.shots.len(), self.boxes.len()) {
                        self.flow.left.add(if n.descendants().any(|d| d.is("chart")) {
                            "charts"
                        } else {
                            "drawings"
                        });
                    }
                }
                "ruby" => {
                    if let Some(base) = n.kid("rubyBase") {
                        self.flow.say(out, piece(std::mem::take(&mut text)))?;
                        self.inline(base, link, out)?;
                    }
                }
                _ => {}
            }
        }
        if !text.is_empty() {
            self.flow.say(out, piece(text))?;
        }
        Ok(())
    }
    /// Pictures and text boxes inside a drawing, whichever program made it.
    fn drawing(&mut self, n: Node<'_, '_>, label: &str, link: Option<&str>, out: &mut Vec<Piece>) -> Result<()> {
        let id = match n.tag_name().name() {
            "AlternateContent" => {
                return chosen(n).map_or(Ok(()), |n| self.drawing(n, label, link, out));
            }
            "txbxContent" => {
                self.boxes.push(n.id());
                return Ok(());
            }
            "blip" if n.rel("embed").is_none() && n.rel("link").is_some() => {
                self.flow.left.add("pictures that are not in the file");
                return Ok(());
            }
            "blip" => n.rel("embed"),
            "imagedata" => n.rel("id"),
            _ => None,
        };
        if let Some(part) = id.and_then(|id| self.rels.get(id)) {
            if part.outside {
                self.flow.left.add("pictures that are not in the file");
                return Ok(());
            }
            let name = part.target.clone();
            let data = self.pack.bytes(&name).unwrap_or_default();
            let mut piece = self.flow.picture(data, label, &name);
            piece.link = link.filter(|l| super::rich::safe_link(l)).map(str::to_owned);
            out.push(piece);
        }
        for c in n.children().filter(|c| c.is_element()) {
            self.drawing(c, label, link, out)?;
        }
        Ok(())
    }
    fn table(&mut self, t: Node<'_, '_>) -> Result<()> {
        let rows = parts(t, "tr");
        let one = |r: &Node<'_, '_>| parts(*r, "tc").len() < 2;
        if rows.iter().all(one) {
            // A frame around text, and no table.
            for cell in rows.into_iter().flat_map(|r| parts(r, "tc")) {
                self.blocks(cell)?;
            }
            return Ok(());
        }
        let mut grid = vec![];
        for r in rows {
            if self.hidden.contains(r) {
                self.flow.left.add("hidden text");
                continue;
            }
            let mut row = vec![];
            for c in parts(r, "tc") {
                let props = c.kid("tcPr");
                let below = props
                    .and_then(|p| p.kid("vMerge"))
                    .is_some_and(|m| m.at("val") != Some("restart"));
                let mut runs = vec![];
                if !below {
                    self.cell(c, &mut runs)?;
                }
                row.push(self.flow.line(runs));
                let span = props.and_then(|p| number::<usize>(p, "gridSpan")).unwrap_or(1);
                row.extend((1..span.min(100)).map(|_| String::new()));
            }
            self.flow.count(row.len())?;
            grid.push(row);
        }
        self.flow.table(grid)
    }
    /// Everything in a cell as one line. A table inside it gives its words.
    fn cell(&mut self, parent: Node<'_, '_>, out: &mut Vec<Piece>) -> Result<()> {
        for n in parent.children().filter(|n| n.is_element()) {
            match n.tag_name().name() {
                "p" => {
                    if !out.is_empty() {
                        out.push(Piece {
                            text: " ".into(),
                            ..Default::default()
                        });
                    }
                    self.inline(n, None, out)?;
                    for id in std::mem::take(&mut self.boxes) {
                        if let Some(inside) = n.document().get_node(id) {
                            self.cell(inside, out)?;
                        }
                    }
                }
                "tbl" | "tr" | "tc" | "sdt" | "sdtContent" | "ins" | "customXml" => self.cell(n, out)?,
                _ => {}
            }
        }
        Ok(())
    }
}
/// Rows of a table or cells of a row, also those inside a content control.
fn parts<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Vec<Node<'a, 'i>> {
    let mut out = vec![];
    for c in n.children().filter(|c| c.is_element()) {
        if c.is(name) {
            out.push(c);
        } else if matches!(c.tag_name().name(), "sdt" | "sdtContent" | "ins" | "customXml") {
            out.extend(parts(c, name));
        }
    }
    out
}
