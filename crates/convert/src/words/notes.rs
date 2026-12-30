//! A footnote and an endnote can have the same number. Each has its own part,
//! relationship and sequence. Only a single visible text node is editable.
use super::{
    append, bad, has, large, privacy::Styles, rels, run, set, tree, x, xml, Node, Parts, Result, HEAD, REL, RELS,
    TYPES, W,
};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

const MAX: usize = 4 << 20;
const TYPES_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

pub(super) fn anchors(b: &super::Block) -> impl Iterator<Item = (usize, bool, &str)> {
    let mut at = 0;
    b.runs.iter().filter_map(move |p| {
        at += p.text.len();
        Some((at, p.endnote.is_some(), p.note()?.as_str()))
    })
}

struct Entry {
    text: String,
    words: Range<usize>,
    whole: Range<usize>,
    replacement: Option<String>,
}

#[derive(Default)]
pub(super) struct Part {
    kind: &'static str,
    protected: bool,
    highest: i32,
    defined: HashSet<i32>,
    entries: HashMap<i32, Entry>,
    references: HashSet<i32>,
    reused: HashSet<i32>,
    added: String,
}

fn number(n: Node<'_, '_>) -> Option<i32> {
    let id = n.attribute((W, "id"))?;
    let value = id.parse::<i32>().ok()?;
    (id == value.to_string()).then_some(value)
}

fn simple(n: Node<'_, '_>, marker: &str) -> Option<Entry> {
    if !matches!(n.attribute((W, "type")), None | Some("normal")) {
        return None;
    }
    let mut children = n.children().filter(Node::is_element);
    let p = children.next()?;
    if children.next().is_some() || !p.has_tag_name((W, "p")) {
        return None;
    }
    let mut marked = false;
    let mut space = false;
    let mut words = None;
    for r in p.children().filter(Node::is_element) {
        if r.has_tag_name((W, "pPr")) && !marked && properties(r) {
            continue;
        }
        if !r.has_tag_name((W, "r")) {
            return None;
        }
        for c in r.children().filter(Node::is_element) {
            if c.has_tag_name((W, "rPr")) && properties(c) {
                continue;
            }
            if !marked && c.has_tag_name((W, marker)) && !c.has_children() && c.attributes().len() == 0 {
                marked = true;
            } else if !marked || words.is_some() {
                return None;
            } else if !space
                && (c.has_tag_name((W, "tab")) && !c.has_children()
                    || c.has_tag_name((W, "t")) && c.text() == Some(" ") && c.children().count() == 1)
            {
                space = true;
            } else if c.has_tag_name((W, "t")) && c.children().count() == 1 && c.first_child()?.is_text() {
                words = Some(c.first_child()?);
            } else {
                return None;
            }
        }
    }
    let words = words?;
    let text = words.text()?;
    valid(text).then(|| Entry {
        text: text.into(),
        words: words.range(),
        whole: n.range(),
        replacement: None,
    })
}

fn properties(n: Node<'_, '_>) -> bool {
    n.children().filter(Node::is_element).all(|c| {
        c.tag_name().namespace() == Some(W)
            && !c.has_children()
            && matches!(
                c.tag_name().name(),
                "pStyle"
                    | "rStyle"
                    | "vertAlign"
                    | "b"
                    | "i"
                    | "u"
                    | "rFonts"
                    | "sz"
                    | "szCs"
                    | "lang"
                    | "color"
                    | "spacing"
            )
    })
}

fn valid(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= 4096 && !text.chars().any(char::is_control)
}

impl Part {
    fn path(&self) -> String {
        format!("word/{}s.xml", self.kind)
    }
    fn content_type(&self) -> String {
        format!(
            "application/vnd.openxmlformats-officedocument.wordprocessingml.{}s+xml",
            self.kind
        )
    }
    // Never reuse a file just because its name looks familiar, or create a second
    // destination for an existing relationship.
    fn links(&self, parts: &Parts, exists: bool) -> Result<()> {
        let path = format!("/{}", self.path());
        let content = self.content_type();
        let raw = xml(parts, TYPES)?;
        if raw.len() > MAX {
            return Err(large());
        }
        let types = tree(raw)?;
        let root = types.root_element();
        let mut declared = false;
        for n in root.children().filter(Node::is_element) {
            let name = n.attribute("PartName").unwrap_or_default();
            let mime = n.attribute("ContentType").unwrap_or_default();
            if name.eq_ignore_ascii_case(&path) || mime == content {
                if declared || !n.has_tag_name((TYPES_NS, "Override")) || name != path || mime != content {
                    return Err(bad());
                }
                declared = true;
            }
        }
        if declared != exists || !root.has_tag_name((TYPES_NS, "Types")) {
            return Err(bad());
        }
        if !has(parts, RELS) {
            return if exists { Err(bad()) } else { Ok(()) };
        }
        let rels = tree(xml(parts, RELS)?)?;
        let root = rels.root_element();
        let mut ids = HashSet::new();
        let mut linked = false;
        let kind = format!("{}s", self.kind);
        let relation = format!("{REL}/{kind}");
        let file = format!("{kind}.xml");
        for n in root.children().filter(Node::is_element) {
            let id = n.attribute("Id").ok_or_else(bad)?;
            if id.is_empty() || !ids.insert(id) {
                return Err(bad());
            }
            let target = n.attribute("Target").unwrap_or_default();
            let ty = n.attribute("Type").unwrap_or_default();
            if ty.rsplit('/').next() == Some(kind.as_str())
                || target.eq_ignore_ascii_case(&file)
                || target.eq_ignore_ascii_case(&path)
            {
                if linked
                    || !n.has_tag_name((RELS_NS, "Relationship"))
                    || ty != relation
                    || (target != path && target != file)
                    || !matches!(n.attribute("TargetMode"), None | Some("Internal"))
                {
                    return Err(bad());
                }
                linked = true;
            }
        }
        if linked != exists || !root.has_tag_name((RELS_NS, "Relationships")) {
            return Err(bad());
        }
        Ok(())
    }

    pub fn open(parts: &Parts, styles: &Styles, kind: &'static str) -> Result<Self> {
        let mut part = Self {
            kind,
            ..Default::default()
        };
        let path = part.path();
        let exists = has(parts, &path);
        part.protected = part.links(parts, exists).is_err();
        if !exists || part.protected {
            return Ok(part);
        }
        let raw = xml(parts, &path)?;
        if raw.len() > MAX {
            return Err(large());
        }
        let doc = tree(raw)?;
        let root = doc.root_element();
        let hidden = styles.hidden(root);
        let marker = format!("{kind}Ref");
        part.protected =
            !root.has_tag_name((W, format!("{kind}s").as_str())) || root.lookup_namespace_uri(Some("w")) != Some(W);
        for n in root.children().filter(Node::is_element) {
            let Some(id) = number(n).filter(|id| part.defined.insert(*id) && n.has_tag_name((W, kind))) else {
                part.protected = true;
                break;
            };
            part.highest = part.highest.max(id);
            if id > 0 && !n.descendants().any(|c| hidden.contains(c)) {
                if let Some(entry) = simple(n, &marker) {
                    part.entries.insert(id, entry);
                }
            }
        }
        Ok(part)
    }

    pub fn count(&mut self, n: Node<'_, '_>) -> Option<&str> {
        // A dangling reference must never start pointing at newly written words.
        if !number(n).is_some_and(|id| id > 0 && self.defined.contains(&id) && self.references.insert(id)) {
            self.protected = true;
        }
        self.get(n)
    }

    pub fn get(&self, n: Node<'_, '_>) -> Option<&str> {
        if self.protected || n.attributes().len() != 1 || n.has_children() {
            return None;
        }
        if !n.parent()?.has_tag_name((W, "r"))
            || n.next_sibling_element().is_some()
            || n.prev_sibling_element()
                .is_some_and(|c| c.prev_sibling_element().is_some() || !c.has_tag_name((W, "rPr")) || !properties(c))
        {
            return None;
        }
        Some(&self.entries.get(&number(n)?)?.text)
    }

    pub fn revise(&mut self, reference: Node<'_, '_>, text: &str) -> Result<()> {
        if self.protected || !valid(text) || !reference.has_tag_name((W, format!("{}Reference", self.kind).as_str())) {
            return Err(bad());
        }
        let id = number(reference).ok_or_else(bad)?;
        let entry = self.entries.get_mut(&id).ok_or_else(bad)?;
        if entry.text != text {
            entry.replacement = Some(x(text));
        }
        Ok(())
    }

    pub fn sign(&mut self, text: &str, old: Option<Node<'_, '_>>, src: &str) -> Result<String> {
        if self.protected || !valid(text) {
            return Err(bad());
        }
        let kind = self.kind;
        let tag = format!("{kind}Reference");
        if let Some(sign) = old.and_then(|run| {
            let parent = run.parent().filter(|p| p.has_tag_name((W, "hyperlink")));
            if parent.is_some_and(|p| p.last_element_child() != Some(run)) {
                return None;
            }
            parent.unwrap_or(run).next_sibling_element()
        }) {
            // Splitting a run can put a new note before the original one. The
            // first piece with that origin must not take the original's ID.
            if sign
                .children()
                .find(|n| n.has_tag_name((W, tag.as_str())))
                .and_then(number)
                .is_some_and(|id| {
                    self.entries.get(&id).is_some_and(|entry| entry.text == text) && self.reused.insert(id)
                })
            {
                return Ok(src[sign.range()].to_owned());
            }
        }
        if self.highest >= 2_000_000_000 || self.added.len() >= MAX {
            return Err(large());
        }
        self.highest += 1;
        let id = self.highest;
        self.added.push_str(&format!(
            r#"<w:{kind} w:id="{id}"><w:p><w:r><w:{kind}Ref/><w:tab/></w:r>{}</w:p></w:{kind}>"#,
            run(text, "", false)
        ));
        Ok(format!(
            r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:{tag} w:id="{id}"/></w:r>"#
        ))
    }

    pub fn finish(mut self, parts: &mut Parts, output: Node<'_, '_>, ids: &HashSet<String>) -> Result<bool> {
        if self.protected || self.references.is_empty() && self.added.is_empty() {
            return Ok(false);
        }
        let kind = self.kind;
        let path = self.path();
        let tag = format!("{kind}Reference");
        for id in output
            .descendants()
            .filter(|n| n.has_tag_name((W, tag.as_str())))
            .filter_map(number)
        {
            self.references.remove(&id);
        }
        // Remove only the simple definitions whose one original reference went away.
        let mut edits = vec![];
        for (id, entry) in self.entries {
            if self.references.contains(&id) {
                edits.push((entry.whole, String::new()));
            } else if let Some(words) = entry.replacement {
                edits.push((entry.words, words));
            }
        }
        if edits.is_empty() && self.added.is_empty() {
            return Ok(false);
        }
        let data = if has(parts, &path) {
            let raw = xml(parts, &path)?;
            let root = tree(raw)?.root_element().range();
            let end = root.start + raw[root].rfind("</").ok_or_else(bad)?;
            edits.push((end..end, self.added));
            edits.sort_by_key(|e| e.0.start);
            let mut data = String::new();
            let mut at = 0;
            for (range, text) in edits {
                data.push_str(raw.get(at..range.start).ok_or_else(bad)?);
                data.push_str(&text);
                at = range.end;
            }
            data.push_str(&raw[at..]);
            data
        } else {
            let id = (0..=ids.len())
                .map(|i| format!("r{kind}s{i}"))
                .find(|id| !ids.contains(id))
                .ok_or_else(bad)?;
            if !has(parts, RELS) {
                set(parts, RELS, rels(&[]));
            }
            append(
                parts,
                RELS,
                "Relationships",
                &format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}s" Target="{kind}s.xml"/>"#),
            )?;
            append(
                parts,
                TYPES,
                "Types",
                &format!(
                    r#"<Override PartName="/{path}" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}s+xml"/>"#
                ),
            )?;
            format!(
                r#"{HEAD}<w:{kind}s xmlns:w="{W}"><w:{kind} w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:{kind}><w:{kind} w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:{kind}>{}</w:{kind}s>"#,
                self.added
            )
        };
        if data.len() > MAX {
            return Err(large());
        }
        set(parts, &path, data);
        Ok(true)
    }
}
