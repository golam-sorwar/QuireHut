//! Text pieces carry a source range index, never caller-supplied XML.
//! Only known, visible paragraph runs can donate their properties.
use super::{
    append, bad, format, has, large, lists::Lists, privacy::Styles, rels, run, set, tree, x, xml, Block, Node, Parts,
    Result, HEAD, REL, RELS, TYPES, W,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
pub struct Piece {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<format::Appearance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footnote: Option<String>,
    /// Something in a header or footer that is worked out, such as the number of the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// A picture in a header or footer. One of the file is only shown small, and keeps its bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<super::picture::Picture>,
}
const FOOT: &str = "word/footnotes.xml";

#[derive(Default)]
pub(super) struct Extras {
    pub lists: Lists,
    /// The pages of each section of the file, by the place where it stands.
    pub sections: HashMap<usize, super::page::Paper>,
    links: HashMap<String, String>,
    notes: HashMap<i32, String>,
    highest: i32,
    ids: HashSet<String>,
    link_ids: HashMap<String, String>,
    reused_notes: HashSet<i32>,
    relationships: String,
    footnotes: String,
}
pub(crate) fn safe_link(s: &str) -> bool {
    if s.len() > 2048
        || s.chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | '"' | '<' | '>'))
    {
        return false;
    }
    if let Some(mail) = s.strip_prefix("mailto:") {
        return mail.contains('@') && !mail.contains(['?', '#', '%']);
    }
    s.strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .is_some_and(|url| {
            let host = url.split(['/', '?', '#']).next().unwrap_or_default();
            !host.is_empty() && !host.contains(['@', '%'])
        })
}
impl Extras {
    pub fn read(parts: &Parts, styles: &Styles) -> Result<Self> {
        let mut out = Self {
            lists: Lists::read(parts)?,
            ..Self::default()
        };
        if has(parts, RELS) {
            let raw = xml(parts, RELS)?;
            if raw.len() > 4 << 20 {
                return Err(large());
            }
            let rels = tree(raw)?;
            for n in rels.root_element().children().filter(Node::is_element) {
                let Some(id) = n.attribute("Id") else { continue };
                out.ids.insert(id.to_owned());
                if n.attribute("Type").is_some_and(|s| s.ends_with("/hyperlink"))
                    && n.attribute("TargetMode") == Some("External")
                {
                    if let Some(url) = n.attribute("Target").filter(|s| safe_link(s)) {
                        out.links.insert(id.into(), url.into());
                        // Only reuse short, plain relationship identifiers in generated XML.
                        if !id.is_empty()
                            && id.len() <= 128
                            && id.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
                        {
                            out.link_ids.entry(url.to_owned()).or_insert_with(|| id.to_owned());
                        }
                    }
                }
            }
        }
        if has(parts, FOOT) {
            let raw = xml(parts, FOOT)?;
            if raw.len() > 4 << 20 {
                return Err(large());
            }
            let doc = tree(raw)?;
            let hidden = styles.hidden(doc.root_element());
            for n in doc
                .root_element()
                .children()
                .filter(|n| n.has_tag_name((W, "footnote")))
            {
                let Some(id) = n.attribute((W, "id")).and_then(|i| i.parse::<i32>().ok()) else {
                    continue;
                };
                out.highest = out.highest.max(id);
                if n.descendants().any(|c| hidden.contains(c))
                    || n.children().filter(|c| c.has_tag_name((W, "p"))).count() != 1
                {
                    continue;
                }
                let text: String = n
                    .descendants()
                    .filter(|n| n.has_tag_name((W, "t")))
                    .filter_map(|n| n.text())
                    .collect();
                if !text.is_empty() && text.len() <= 4096 {
                    out.notes.insert(id, text);
                }
            }
        }
        Ok(out)
    }
    /// One target can be shared by thousands of small runs in the source.
    /// Bound the expanded stream before materialising its strings in the editable model.
    pub fn check_budget(&self, body: Node<'_, '_>) -> Result<()> {
        if body.children().filter(super::paragraph).take(10001).count() > 10000 {
            return Err(large());
        }
        let mut bytes = 4usize << 20;
        let mut count = 0;
        for node in body.descendants().filter(Node::is_element) {
            let text = if node.has_tag_name((W, "r")) {
                count += 1;
                if count > 100_000 {
                    return Err(large());
                }
                node.parent()
                    .filter(|n| n.has_tag_name((W, "hyperlink")))
                    .and_then(|n| n.attribute((REL, "id")))
                    .and_then(|id| self.links.get(id))
            } else if node.has_tag_name((W, "footnoteReference")) {
                node.attribute((W, "id"))
                    .and_then(|i| i.parse::<i32>().ok())
                    .and_then(|id| self.notes.get(&id))
            } else {
                None
            };
            if let Some(text) = text {
                bytes = bytes.checked_sub(text.len()).ok_or_else(large)?;
            }
        }
        Ok(())
    }
    /// Reuse a note only when it belongs to this same source paragraph and has
    /// unchanged wording. Splitting a styled run cannot duplicate its reference.
    fn keep_note(&mut self, run: Node<'_, '_>, original: Node<'_, '_>, text: &str) -> Option<i32> {
        if !original.range().contains(&run.range().start) {
            return None;
        }
        let container = run.parent().filter(|n| n.has_tag_name((W, "hyperlink"))).unwrap_or(run);
        let reference = container
            .next_sibling_element()?
            .children()
            .find(|n| n.has_tag_name((W, "footnoteReference")))?;
        let id = reference.attribute((W, "id"))?.parse::<i32>().ok()?;
        (self.notes.get(&id)? == text && self.reused_notes.insert(id)).then_some(id)
    }
    pub fn paragraph(&self, n: Node<'_, '_>, b: &mut Block) -> bool {
        if !n.has_tag_name((W, "p")) || n.lookup_namespace_uri(Some("w")) != Some(W) {
            return false;
        }
        let mut pieces: Vec<Piece> = Vec::new();
        for child in n.children().filter(Node::is_element) {
            if child.has_tag_name((W, "pPr")) {
                continue;
            }
            let link = if child.has_tag_name((W, "hyperlink")) {
                let Some(url) = child.attribute((REL, "id")).and_then(|id| self.links.get(id)) else {
                    return false;
                };
                Some(url)
            } else {
                None
            };
            for r in child
                .children()
                .filter(Node::is_element)
                .filter(|_| link.is_some())
                .chain((link.is_none()).then_some(child))
            {
                if !r.has_tag_name((W, "r")) {
                    return false;
                }
                let mut piece = Piece {
                    format: format::read(r),
                    origin: Some(r.range().start),
                    link: link.cloned(),
                    ..Default::default()
                };
                let mut foot = false;
                for t in r.children().filter(Node::is_element) {
                    if t.has_tag_name((W, "rPr")) || t.has_tag_name((W, "lastRenderedPageBreak")) {
                        continue;
                    }
                    if t.has_tag_name((W, "t")) {
                        piece.text.push_str(t.text().unwrap_or_default());
                    } else if t.has_tag_name((W, "br")) && t.attributes().len() == 0 {
                        piece.text.push('\n');
                    } else if t.has_tag_name((W, "tab")) {
                        piece.text.push('\t');
                    } else if t.has_tag_name((W, "footnoteReference")) {
                        let Some(text) = t
                            .attribute((W, "id"))
                            .and_then(|s| s.parse::<i32>().ok())
                            .and_then(|id| self.notes.get(&id))
                        else {
                            return false;
                        };
                        let Some(last) = pieces.last_mut() else {
                            return false;
                        };
                        if foot || last.footnote.is_some() {
                            return false;
                        }
                        last.footnote = Some(text.clone());
                        foot = true;
                    } else {
                        return false;
                    }
                }
                if !foot {
                    pieces.push(piece);
                } else if !piece.text.is_empty() {
                    return false;
                }
            }
        }
        b.list = self.lists.get(n);
        b.format = format::read(n);
        if pieces.len() > 1 || pieces.iter().any(|p| p.link.is_some() || p.footnote.is_some()) {
            b.runs = pieces;
            b.format = b
                .format
                .take()
                .map(format::Appearance::paragraph)
                .filter(|f| f != &Default::default());
        } else {
            b.origin = pieces.first().and_then(|p| p.origin);
        }
        true
    }
    fn relationship(&mut self, link: &str) -> Result<String> {
        if !safe_link(link) {
            return Err(bad());
        }
        if let Some(id) = self.link_ids.get(link) {
            return Ok(id.clone());
        }
        let mut i = self.ids.len();
        if self.link_ids.len() >= 4096 {
            return Err(large());
        }
        while !self.ids.insert(format!("rLink{i}")) {
            i += 1;
        }
        let id = format!("rLink{i}");
        self.link_ids.insert(link.to_owned(), id.clone());
        self.relationships.push_str(&format!(
            r#"<Relationship Id="{id}" Type="{REL}/hyperlink" Target="{}" TargetMode="External"/>"#,
            x(link)
        ));
        Ok(id)
    }
    fn note(&mut self, text: &str) -> Result<i32> {
        if text.is_empty()
            || text.len() > 4096
            || text.chars().any(char::is_control)
            || self.highest >= 2_000_000_000
            || self.footnotes.len() >= 4 << 20
        {
            return Err(bad());
        }
        self.highest += 1;
        let id = self.highest;
        self.footnotes.push_str(&format!(
            r#"<w:footnote w:id="{id}"><w:p><w:r><w:footnoteRef/><w:tab/></w:r>{}</w:p></w:footnote>"#,
            run(text, "", false)
        ));
        Ok(id)
    }
    pub fn finish(self, parts: &mut Parts) -> Result<()> {
        self.lists.finish(parts)?;
        if self.relationships.is_empty() && self.footnotes.is_empty() {
            return Ok(());
        }
        if !has(parts, RELS) {
            set(parts, RELS, rels(&[]));
        }
        if !self.relationships.is_empty() {
            append(parts, RELS, "Relationships", &self.relationships)?;
        }
        if !self.footnotes.is_empty() {
            if !has(parts, FOOT) {
                if self.ids.contains("rNotes") || xml(parts, TYPES)?.contains("/word/footnotes.xml") {
                    return Err(bad());
                }
                append(
                    parts,
                    RELS,
                    "Relationships",
                    &format!(r#"<Relationship Id="rNotes" Type="{REL}/footnotes" Target="footnotes.xml"/>"#),
                )?;
                append(
                    parts,
                    TYPES,
                    "Types",
                    r#"<Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/>"#,
                )?;
                set(
                    parts,
                    FOOT,
                    format!(
                        r#"{HEAD}<w:footnotes xmlns:w="{W}"><w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote></w:footnotes>"#
                    ),
                );
            }
            append(parts, FOOT, "w:footnotes", &self.footnotes)?;
        }
        Ok(())
    }
}

pub(super) struct Writer<'a, 'b> {
    pub extras: Extras,
    pub origins: HashMap<usize, Node<'a, 'b>>,
    /// Paragraphs of the file that can give a new one their style and settings.
    pub likes: HashMap<usize, Node<'a, 'b>>,
    pub comments: String,
    pub track: bool,
    pub id: u64,
    /// The next number for a mark that stands around some words only.
    pub mark: u64,
}

impl Writer<'_, '_> {
    fn around(&mut self, change: Option<(&str, &str)>, inside: &str) -> String {
        let Some((tag, who)) = change else {
            return inside.to_owned();
        };
        self.mark += 1;
        format!(r#"<w:{tag} w:id="{}" {who}>{inside}</w:{tag}>"#, self.mark)
    }
    /// The target of a link, with what else the original says about it, such as a place inside the page.
    fn link(&mut self, link: &str, old: Option<Node<'_, '_>>) -> Result<String> {
        let same = old
            .and_then(|r| r.parent())
            .filter(|n| n.has_tag_name((W, "hyperlink")))
            .filter(|n| {
                let target = n.attribute((REL, "id")).and_then(|id| self.extras.links.get(id));
                target.is_some_and(|t| t == link)
            });
        let id = self.extras.relationship(link)?;
        let mut out = format!(r#"<w:hyperlink xmlns:r="{REL}" r:id="{id}""#);
        for a in same.iter().flat_map(|n| n.attributes()) {
            if a.namespace() == Some(W) {
                out.push_str(&format!(r#" w:{}="{}""#, a.name(), x(a.value())));
            }
        }
        out.push('>');
        Ok(out)
    }
    /// The words of a paragraph. `change` is the mark of a suggestion, `ins` or `del`, and who made it.
    /// Word wants that mark inside a link and not around it.
    pub fn pieces(
        &mut self,
        block: &Block,
        src: &str,
        style: &str,
        original: Option<Node<'_, '_>>,
        change: Option<(&str, &str)>,
    ) -> Result<String> {
        let deleted = change.is_some_and(|c| c.0 == "del");
        if block.runs.is_empty() {
            if change.is_some() && block.text.is_empty() {
                return Ok(String::new());
            }
            return Ok(self.around(change, &run(&block.text, style, deleted)));
        }
        let mut out = String::new();
        if block.runs.len() > 10000 || !block.runs.iter().flat_map(|p| p.text.bytes()).eq(block.text.bytes()) {
            return Err(bad());
        }
        for p in &block.runs {
            if p.field.is_some() {
                return Err(bad());
            }
            let old = p
                .origin
                .map(|i| self.origins.get(&i).copied().ok_or_else(bad))
                .transpose()?;
            let scratch = Block {
                format: p.format.clone(),
                text: p.text.clone(),
                ..Default::default()
            };
            let (_, rpr) = format::properties(&scratch, old, src, None, format::turns(&scratch, old))?;
            let r = self.around(change, &run(&p.text, &rpr, deleted));
            if let Some(link) = &p.link {
                out.push_str(&self.link(link, old)?);
                out.push_str(&r);
                out.push_str("</w:hyperlink>");
            } else {
                out.push_str(&r);
            }
            if let Some(note) = &p.footnote {
                let id = match old
                    .zip(original)
                    .and_then(|(run, parent)| self.extras.keep_note(run, parent, note))
                {
                    Some(id) => id,
                    None => self.extras.note(note)?,
                };
                let sign = format!(
                    r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteReference w:id="{id}"/></w:r>"#
                );
                out.push_str(&self.around(change, &sign));
            }
            if out.len() > 12 << 20 {
                return Err(large());
            }
        }
        Ok(out)
    }
}
