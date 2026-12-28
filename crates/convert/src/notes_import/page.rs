//! Web pages for a note. The page is a tree of names and words here: no script runs, no address is opened and no
//! style is applied, except that what a visitor would not see is left out.
use super::{target, Files};
use crate::{
    builtin::{
        css::{declarations, Sheet, Tree},
        html::{unbase64, Dom},
    },
    words::{
        flow::{clean, Flow},
        format::Appearance,
        lists::List,
        rich::{safe_link, Piece},
    },
};
use ff_core::{FfError, Result};
use std::rc::Rc;

/// Steps that finding hidden parts may take for a whole page.
const WORK: usize = 50_000_000;
/// Quotes in quotes and lists in lists that keep their depth.
const DEEP: u8 = 6;

#[derive(Clone, Default)]
struct Around {
    look: Appearance,
    link: Option<Rc<str>>,
    /// Inside a cell everything stands on one line.
    cell: bool,
    /// Lists around this place.
    lists: u8,
    quotes: u8,
}
struct Reader<'a> {
    dom: &'a Dom,
    styles: Sheet,
    work: usize,
    flow: Flow,
    files: &'a Files,
    name: &'a str,
    /// The list item whose first words are still to come, and the block it became.
    item: Option<List>,
    at: usize,
    /// Numbered lists so far, so that each one counts for itself.
    numbered: u32,
}

/// The text of a page in the encoding it names.
pub(super) fn decoded(bytes: &[u8]) -> String {
    if std::str::from_utf8(bytes).is_ok() || bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return crate::builtin::pack::decoded(bytes);
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(2_048)]).to_ascii_lowercase();
    let named = head.split_once("charset=").map(|(_, rest)| {
        let rest = rest.trim_start_matches(['"', '\'', ' ']);
        rest.split(['"', '\'', ' ', '>', ';', '/'])
            .next()
            .unwrap_or("")
            .to_owned()
    });
    let named = named.and_then(|n| encoding_rs::Encoding::for_label(n.as_bytes()));
    named.unwrap_or(encoding_rs::WINDOWS_1252).decode(bytes).0.into_owned()
}

pub(super) fn page(bytes: &[u8], name: &str, files: &Files) -> Result<Flow> {
    let dom = Dom::read(&decoded(bytes))?;
    let mut styles = Sheet::default();
    for n in (0..dom.0.len()).filter(|n| dom.tag(*n) == "style") {
        styles.add(&dom.inside(n), 640.0);
    }
    styles.only(&["display", "visibility"]);
    let mut r = Reader {
        dom: &dom,
        styles,
        work: WORK,
        flow: Flow::default(),
        files,
        name,
        item: None,
        at: usize::MAX,
        numbered: 0,
    };
    let mut line = vec![];
    r.kids(0, &Around::default(), &mut line)?;
    r.flush(&Around::default(), &mut line);
    Ok(r.flow)
}

/// Parts that stand on lines of their own.
fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "html"
            | "body"
            | "div"
            | "p"
            | "dl"
            | "dt"
            | "dd"
            | "center"
            | "form"
            | "fieldset"
            | "legend"
            | "address"
            | "article"
            | "aside"
            | "footer"
            | "header"
            | "main"
            | "nav"
            | "section"
            | "figure"
            | "figcaption"
            | "details"
            | "summary"
            | "caption"
            | "hgroup"
            | "search"
            | "dialog"
            | "li"
            | "tr"
            | "optgroup"
            | "option"
    )
}
/// Parts that a cell of a Markdown table can't hold.
fn is_large(tag: &str) -> bool {
    let heading = tag.len() == 2 && tag.starts_with('h') && tag != "hr";
    heading
        || matches!(
            tag,
            "table" | "ul" | "ol" | "menu" | "dir" | "pre" | "blockquote" | "hr"
        )
}
/// A fence that nothing in the words can close.
fn fence(words: &str, least: usize) -> String {
    let longest = words.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(least.max(longest + 1))
}

impl Reader<'_> {
    fn hidden(&mut self, n: usize) -> Result<bool> {
        let dom = self.dom;
        if dom.tag(n) == "dialog" && dom.attr(n, "open").is_none() {
            return Ok(true);
        }
        let mut all = self.styles.within(dom, n, &mut self.work);
        if self.work == 0 {
            return Err(FfError::invalid(
                "This page is too complex to read here. Open it in a browser and copy the part you need.",
            ));
        }
        if dom.attr(n, "hidden").is_some() {
            all.insert(0, ("display".into(), "none".into(), false));
        }
        all.extend(declarations(dom.attr(n, "style").unwrap_or("")));
        // Strong declarations win.
        all.sort_by_key(|d| d.2);
        let last = |name: &str| all.iter().rfind(|d| d.0 == name).map(|d| d.1.to_ascii_lowercase());
        Ok(last("display").as_deref() == Some("none")
            || matches!(last("visibility").as_deref(), Some("hidden" | "collapse")))
    }
    fn kids(&mut self, n: usize, a: &Around, line: &mut Vec<Piece>) -> Result<()> {
        let dom = self.dom;
        for k in &dom.0[n].kids {
            self.node(*k, a, line)?;
        }
        Ok(())
    }
    /// Words with every stretch of white space as one space.
    fn say(&mut self, words: &str, a: &Around, line: &mut Vec<Piece>) -> Result<()> {
        let mut text = String::with_capacity(words.len());
        let mut space = line.last().is_none_or(|p| p.text.ends_with([' ', '\n']));
        for c in words.chars() {
            let blank = c.is_whitespace() && !matches!(c, '\u{A0}' | '\u{202F}' | '\u{2007}');
            if !blank {
                text.push(c);
            } else if !space {
                text.push(' ');
            }
            space = blank;
        }
        if text.is_empty() {
            return Ok(());
        }
        let piece = Piece {
            text,
            format: Some(a.look.clone()),
            link: a.link.as_deref().map(str::to_owned),
            ..Default::default()
        };
        self.flow.say(line, piece)
    }
    /// Ends a line of words. The first one of an item gets its bullet, and the next ones stay in the item.
    fn flush(&mut self, a: &Around, line: &mut Vec<Piece>) {
        if a.cell {
            if line.last().is_some_and(|p| !p.text.ends_with(' ')) {
                line.push(Piece {
                    text: " ".into(),
                    ..Default::default()
                });
            }
            return;
        }
        let runs = std::mem::take(line);
        if runs.iter().all(|r| r.text.trim().is_empty()) {
            return;
        }
        if let Some(list) = self.item.take() {
            self.flow.push(runs, None, Some(list));
            self.at = self.flow.len();
        } else if a.lists == 0 || !self.flow.more(self.at, &runs) {
            self.flow.push(runs, None, None);
        }
    }
    fn node(&mut self, n: usize, a: &Around, line: &mut Vec<Piece>) -> Result<()> {
        let dom = self.dom;
        let tag = dom.tag(n);
        if tag.is_empty() {
            return self.say(&dom.0[n].text, a, line);
        }
        match tag {
            "head" | "style" | "script" | "title" | "template" | "noscript" | "datalist" | "source" | "track"
            | "param" | "area" | "map" | "meta" | "link" | "base" => return Ok(()),
            _ => {}
        }
        if self.hidden(n)? {
            self.flow.left.add("hidden parts");
            return Ok(());
        }
        let mut b = a.clone();
        match tag {
            "b" | "strong" => b.look.bold = Some(true),
            "i" | "em" | "cite" | "var" | "dfn" => b.look.italic = Some(true),
            "s" | "strike" | "del" => b.look.strike = Some(true),
            "sup" => b.look.position = Some("superscript".into()),
            "sub" => b.look.position = Some("subscript".into()),
            "a" => {
                let to = dom.attr(n, "href").map(|h| h.trim().replace(' ', "%20"));
                if let Some(to) = to.filter(|h| safe_link(h)) {
                    b.link = Some(to.into());
                }
            }
            "br" => {
                let piece = Piece {
                    text: if a.cell { " " } else { "\n" }.into(),
                    ..Default::default()
                };
                return self.flow.say(line, piece);
            }
            "img" => return self.picture(n, a, line),
            "svg" | "canvas" => {
                self.flow.left.add("drawings");
                return Ok(());
            }
            "iframe" | "frame" | "object" | "embed" | "video" | "audio" => {
                self.flow.left.add("embedded media");
                return Ok(());
            }
            "input" => {
                let kind = dom.attr(n, "type").unwrap_or("text").to_ascii_lowercase();
                let on = dom.attr(n, "checked").is_some();
                return match kind.as_str() {
                    "checkbox" | "radio" => self.say(if on { "☑ " } else { "☐ " }, a, line),
                    "hidden" | "password" | "file" | "image" => Ok(()),
                    _ => self.say(dom.attr(n, "value").unwrap_or(""), a, line),
                };
            }
            "code" | "kbd" | "samp" | "tt" => return self.code(n, a, line),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if !a.cell => {
                self.flush(a, line);
                self.item = None;
                let mut words = vec![];
                b.cell = true;
                self.kids(n, &b, &mut words)?;
                self.flow.push(words, tag[1..].parse().ok(), None);
                return Ok(());
            }
            "hr" if !a.cell => {
                self.flush(a, line);
                return self.flow.apart("---".into());
            }
            "pre" if !a.cell => {
                self.flush(a, line);
                self.item = None;
                let words = self.plain(n)?;
                let words = words.strip_prefix('\n').unwrap_or(&words).trim_end();
                if !words.is_empty() {
                    self.flow.count(words.len())?;
                    let fence = fence(words, 3);
                    self.flow.apart(format!("{fence}\n{words}\n{fence}"))?;
                }
                return Ok(());
            }
            "blockquote" if !a.cell && a.quotes < DEEP => {
                self.flush(a, line);
                self.item = None;
                (b.quotes, b.lists) = (a.quotes + 1, 0);
                let outer = self.flow.begin();
                let at = std::mem::replace(&mut self.at, usize::MAX);
                self.kids(n, &b, line)?;
                self.flush(&b, line);
                let words = self.flow.end(outer)?;
                self.at = at;
                let quote: Vec<String> = words.lines().map(|l| format!("> {l}")).collect();
                return self.flow.apart(quote.join("\n"));
            }
            "ul" | "ol" | "menu" | "dir" if !a.cell => return self.list(n, &b, line),
            "table" if !a.cell => return self.table(n, &b, line),
            _ => {}
        }
        if is_block(tag) || is_large(tag) {
            self.flush(a, line);
            self.kids(n, &b, line)?;
            self.flush(a, line);
            return Ok(());
        }
        self.kids(n, &b, line)
    }
    fn list(&mut self, n: usize, a: &Around, line: &mut Vec<Piece>) -> Result<()> {
        let dom = self.dom;
        self.flush(a, line);
        let mut b = a.clone();
        b.lists = a.lists.saturating_add(1);
        let ordered = dom.tag(n) == "ol";
        self.numbered += u32::from(ordered);
        let id = ordered.then_some(self.numbered);
        for k in &dom.0[n].kids {
            if dom.tag(*k) != "li" {
                self.node(*k, &b, line)?;
                continue;
            }
            let outer = self.item.replace(List {
                kind: if ordered { "number" } else { "bullet" }.into(),
                level: a.lists.min(DEEP),
                id,
            });
            self.at = usize::MAX;
            self.node(*k, &b, line)?;
            // An item without words has no bullet either, and one around a list keeps waiting for its own.
            self.item = outer;
        }
        self.flush(&b, line);
        self.at = usize::MAX;
        Ok(())
    }
    /// The words of an element as they are written, for code.
    fn plain(&mut self, n: usize) -> Result<String> {
        let dom = self.dom;
        let mut out = String::new();
        let mut open = vec![n];
        while let Some(n) = open.pop() {
            match dom.tag(n) {
                "" => out.push_str(&dom.0[n].text),
                "br" => out.push('\n'),
                "script" | "style" | "template" | "noscript" => {}
                _ if self.hidden(n)? => self.flow.left.add("hidden parts"),
                _ => open.extend(dom.0[n].kids.iter().rev()),
            }
        }
        Ok(clean(&out))
    }
    fn code(&mut self, n: usize, a: &Around, line: &mut Vec<Piece>) -> Result<()> {
        let words = self.plain(n)?.split_whitespace().collect::<Vec<_>>().join(" ");
        if words.is_empty() {
            return Ok(());
        }
        self.flow.count(words.len())?;
        let fence = fence(&words, 1);
        let room = if words.starts_with('`') || words.ends_with('`') {
            " "
        } else {
            ""
        };
        // A line of a cell ends at this sign even inside code.
        let words = if a.cell { words.replace('|', "\\|") } else { words };
        match self.flow.ready(format!("{fence}{room}{words}{room}{fence}")) {
            Some(piece) => line.push(Piece {
                link: a.link.as_deref().map(str::to_owned),
                ..piece
            }),
            None => self.say(&words, a, line)?,
        }
        Ok(())
    }
    /// A picture that the file itself holds, or one beside it in the same ZIP file.
    fn picture(&mut self, n: usize, a: &Around, line: &mut Vec<Piece>) -> Result<()> {
        let dom = self.dom;
        let src = dom.attr(n, "src").unwrap_or("").trim();
        let label = dom.attr(n, "alt").unwrap_or("");
        let inside = src.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("data:"));
        let data = if inside {
            src.split_once(',')
                .filter(|(kind, _)| kind.to_ascii_lowercase().ends_with(";base64"))
                .map(|(_, data)| unbase64(data))
        } else {
            let path = src.split(['?', '#']).next().unwrap_or("");
            let path = path.strip_prefix("./").unwrap_or(path);
            target(self.name, path)
                .and_then(|key| self.files.get(&key))
                .map(|f| f.0.clone())
        };
        let Some(data) = data else {
            self.flow.left.add("pictures that are not in the file");
            let words = label.trim();
            return if words.is_empty() {
                Ok(())
            } else {
                self.say(&format!("(Picture: {words})"), a, line)
            };
        };
        let name = if inside { "a picture of the page" } else { src };
        self.flow.count(1)?;
        let piece = self.flow.picture(data, label, name);
        line.push(Piece {
            link: a.link.as_deref().map(str::to_owned),
            ..piece
        });
        Ok(())
    }
    fn table(&mut self, n: usize, a: &Around, line: &mut Vec<Piece>) -> Result<()> {
        let dom = self.dom;
        self.flush(a, line);
        let mut rows = vec![];
        for k in &dom.0[n].kids {
            match dom.tag(*k) {
                "tr" => rows.push(*k),
                "thead" | "tbody" | "tfoot" if !self.hidden(*k)? => {
                    rows.extend(dom.0[*k].kids.iter().filter(|r| dom.tag(**r) == "tr"));
                }
                "caption" => self.node(*k, a, line)?,
                _ => {}
            }
        }
        let cells = |r: usize| {
            dom.0[r]
                .kids
                .iter()
                .copied()
                .filter(|c| matches!(dom.tag(*c), "td" | "th"))
        };
        // Many pages only use a table to put parts beside each other.
        let mut inside: Vec<usize> = rows.iter().flat_map(|r| cells(*r)).collect();
        let mut large = false;
        while let Some(k) = inside.pop().filter(|_| !large) {
            large = is_large(dom.tag(k));
            inside.extend(&dom.0[k].kids);
        }
        if large || rows.iter().all(|r| cells(*r).count() < 2) {
            for c in rows.iter().flat_map(|r| cells(*r)) {
                self.node(c, a, line)?;
                self.flush(a, line);
            }
            return Ok(());
        }
        self.item = None;
        let mut b = a.clone();
        b.cell = true;
        let mut grid: Vec<Vec<String>> = vec![];
        // Rows that a cell from above still covers, for each column.
        let mut covered: Vec<usize> = vec![];
        for r in rows {
            if self.hidden(r)? {
                self.flow.left.add("hidden parts");
                continue;
            }
            // One more than fits tells that something is missing.
            if grid.len() > 1_000 {
                break;
            }
            let mut row: Vec<String> = vec![];
            let free = |row: &mut Vec<String>, covered: &mut Vec<usize>| {
                while let Some(left) = covered.get_mut(row.len()).filter(|left| **left > 0) {
                    *left -= 1;
                    row.push(String::new());
                }
            };
            for c in cells(r) {
                if self.hidden(c)? {
                    self.flow.left.add("hidden parts");
                    continue;
                }
                free(&mut row, &mut covered);
                if row.len() > 50 {
                    break;
                }
                let mut words = vec![];
                self.kids(c, &b, &mut words)?;
                let words = self.flow.line(words);
                let count = |name: &str, most: usize| {
                    let n = dom.attr(c, name).and_then(|v| v.trim().parse::<usize>().ok());
                    n.unwrap_or(1).clamp(1, most)
                };
                let (across, down) = (count("colspan", 51), count("rowspan", 1_000));
                covered.resize(covered.len().max(row.len() + across), 0);
                covered[row.len()..row.len() + across].fill(down - 1);
                row.push(words);
                row.extend((1..across).map(|_| String::new()));
            }
            free(&mut row, &mut covered);
            self.flow.count(row.len())?;
            grid.push(row);
        }
        self.flow.table(grid)
    }
}
