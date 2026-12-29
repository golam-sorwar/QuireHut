//! Preserve existing numbering and add native nine-level lists for new items.
use super::{append, bad, has, rels, set, tree, xml, Block, Node, Parts, Result, HEAD, REL, RELS, TYPES, W};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct List {
    pub kind: String,
    pub level: u8,
    /// The list of the file it belongs to. Paragraphs with the same one are counted together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
}

const PART: &str = "word/numbering.xml";
const STYLES: &str = "word/styles.xml";

#[derive(Default)]
pub(super) struct Lists {
    definitions: HashMap<u32, u32>,
    /// The first list with the same definition. Word counts on from one to the other, unless a list says otherwise.
    shared: HashMap<u32, u32>,
    types: HashMap<(u32, u8), String>,
    highest: u32,
    /// Lists that the styles named ListBullet and ListNumber belong to.
    styles: HashMap<String, u32>,
    created: Vec<(u32, String, u8)>,
    /// The list each level is in at the present paragraph.
    open: [Option<(String, Option<u32>)>; 9],
}

fn val(n: Node<'_, '_>, name: &str) -> Option<String> {
    n.children()
        .find(|c| c.has_tag_name((W, name)))?
        .attribute((W, "val"))
        .map(str::to_owned)
}

/// The number of every paragraph in its list, counted the way the page and Word do it. Others have 1.
pub(super) fn numbers(blocks: &[Block]) -> Vec<usize> {
    let mut open: [Option<(&str, usize)>; 9] = [None; 9];
    let mut lists: Vec<(Option<u32>, [usize; 9])> = vec![];
    blocks
        .iter()
        .map(|b| {
            let Some(list) = &b.list else {
                open = [None; 9];
                return 1;
            };
            let level = usize::from(list.level.min(8));
            open[level + 1..].fill(None);
            let known = list.id.and_then(|id| lists.iter().position(|l| l.0 == Some(id)));
            let running = open[level]
                .filter(|o| o.0 == list.kind && list.id.is_none())
                .map(|o| o.1);
            let at = known.or(running).unwrap_or_else(|| {
                lists.push((list.id, [0; 9]));
                lists.len() - 1
            });
            open[level] = Some((&list.kind, at));
            let counts = &mut lists[at].1;
            counts[level + 1..].fill(0);
            counts[level] += 1;
            counts[level]
        })
        .collect()
}
impl Lists {
    pub(super) fn read(parts: &Parts) -> Result<Self> {
        let mut lists = Self::default();
        if !has(parts, PART) {
            return Ok(lists);
        }
        if has(parts, STYLES) {
            let doc = tree(xml(parts, STYLES)?)?;
            for style in doc.root_element().children().filter(|n| n.has_tag_name((W, "style"))) {
                let id = style
                    .children()
                    .find(|n| n.has_tag_name((W, "pPr")))
                    .and_then(|p| p.children().find(|n| n.has_tag_name((W, "numPr"))))
                    .and_then(|n| val(n, "numId")?.parse().ok());
                if let Some((name, id)) = style.attribute((W, "styleId")).zip(id) {
                    lists.styles.insert(name.to_owned(), id);
                }
            }
        }
        let doc = tree(xml(parts, PART)?)?;
        let mut firsts = HashMap::new();
        for node in doc.root_element().children().filter(Node::is_element) {
            if let Some(id) = node.attribute((W, "abstractNumId")).and_then(|s| s.parse::<u32>().ok()) {
                lists.highest = lists.highest.max(id);
                for lvl in node.children().filter(|n| n.has_tag_name((W, "lvl"))) {
                    if let Some(i) = lvl.attribute((W, "ilvl")).and_then(|s| s.parse().ok()) {
                        let kind = if val(lvl, "numFmt").as_deref() == Some("bullet") {
                            "bullet"
                        } else {
                            "number"
                        };
                        lists.types.insert((id, i), kind.into());
                    }
                }
            }
            if let Some(id) = node.attribute((W, "numId")).and_then(|s| s.parse::<u32>().ok()) {
                lists.highest = lists.highest.max(id);
                if let Some(key) = val(node, "abstractNumId").and_then(|s| s.parse().ok()) {
                    lists.definitions.insert(id, key);
                    if !node.children().any(|n| n.has_tag_name((W, "lvlOverride"))) {
                        lists.shared.insert(id, *firsts.entry(key).or_insert(id));
                    }
                }
            }
        }
        Ok(lists)
    }
    fn counted(&self, id: u32) -> u32 {
        self.shared.get(&id).copied().unwrap_or(id)
    }
    pub(super) fn entry(&self, id: u32, level: u8) -> List {
        let kind = self
            .definitions
            .get(&id)
            .and_then(|key| self.types.get(&(*key, level)))
            .cloned()
            .unwrap_or_else(|| "number".into());
        List {
            kind,
            level,
            id: Some(self.counted(id)),
        }
    }
    pub(super) fn get(&self, n: Node<'_, '_>) -> Option<List> {
        let p = n.children().find(|c| c.has_tag_name((W, "pPr")))?;
        if let Some(num) = p.children().find(|c| c.has_tag_name((W, "numPr"))) {
            let id = val(num, "numId")?.parse::<u32>().ok()?;
            if id == 0 {
                return None;
            }
            let level = val(num, "ilvl")
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or_default()
                .min(8);
            return Some(self.entry(id, level));
        }
        let name = val(p, "pStyle")?;
        for (prefix, kind) in [("ListBullet", "bullet"), ("ListNumber", "number")] {
            if let Some(suffix) = name.strip_prefix(prefix) {
                return Some(List {
                    kind: kind.into(),
                    level: suffix.parse::<u8>().unwrap_or(1).saturating_sub(1).min(8),
                    id: self.styles.get(&name).map(|id| self.counted(*id)),
                });
            }
        }
        None
    }
    /// The numbering a paragraph needs in the file, or nothing when it has the right one already.
    /// `restyled`: the paragraph gets another style, and a list that came from the old one goes with it.
    /// It has to be asked for every paragraph in order, as an unbroken list is one list in the file too.
    pub(super) fn change(
        &mut self,
        n: Option<Node<'_, '_>>,
        desired: Option<&List>,
        restyled: bool,
    ) -> Result<Option<String>> {
        let own = |p: &Node<'_, '_>| {
            let look = p.children().find(|c| c.has_tag_name((W, "pPr")));
            look.is_some_and(|l| l.children().any(|c| c.has_tag_name((W, "numPr"))))
        };
        let now = n.filter(|p| !restyled || own(p)).and_then(|p| self.get(p));
        let Some(list) = desired else {
            self.open = Default::default();
            // A list of the style has to be switched off.
            return Ok(now.map(|_| "<w:numPr><w:numId w:val=\"0\"/></w:numPr>".into()));
        };
        if list.level > 8 || !matches!(list.kind.as_str(), "number" | "bullet") || self.highest > 2_000_000_000 {
            return Err(bad());
        }
        let level = usize::from(list.level);
        for deeper in self.open.iter_mut().skip(level + 1) {
            *deeper = None;
        }
        let same = |l: &List| l.kind == list.kind && l.level == list.level && (list.id.is_none() || l.id == list.id);
        if let Some(l) = now.filter(same) {
            self.open[level] = Some((list.kind.clone(), l.id));
            return Ok(None);
        }
        let known = list.id.filter(|id| {
            let kind = self
                .definitions
                .get(id)
                .and_then(|key| self.types.get(&(*key, list.level)));
            kind == Some(&list.kind)
        });
        let running = self.open[level]
            .as_ref()
            .filter(|(kind, _)| *kind == list.kind)
            .and_then(|(_, id)| *id);
        let id = match known.or(running) {
            Some(id) => id,
            None => self.fresh(&list.kind, list.level),
        };
        self.open[level] = Some((list.kind.clone(), Some(id)));
        Ok(Some(format!(
            r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{id}"/></w:numPr>"#
        )))
    }
    /// A paragraph that is not written anew. The next one may continue its list.
    pub(super) fn pass(&mut self, list: Option<&List>) {
        let Some(list) = list else {
            self.open = Default::default();
            return;
        };
        let level = usize::from(list.level.min(8));
        self.open[level..].fill(None);
        self.open[level] = Some((list.kind.clone(), list.id));
    }
    /// A list that starts at 1. Bullets have nothing to count, so all of them share one.
    fn fresh(&mut self, kind: &str, level: u8) -> u32 {
        if kind == "bullet" {
            if let Some((id, ..)) = self.created.iter().find(|(_, k, _)| k == kind) {
                return *id;
            }
        }
        self.highest += 1;
        self.created.push((self.highest, kind.to_owned(), level));
        self.highest
    }
    pub(super) fn finish(self, parts: &mut Parts) -> Result<()> {
        if self.created.is_empty() {
            return Ok(());
        }
        if !has(parts, PART) {
            if !has(parts, RELS) {
                set(parts, RELS, rels(&[]));
            }
            if xml(parts, RELS)?.contains("rLists") || xml(parts, TYPES)?.contains("/word/numbering.xml") {
                return Err(bad());
            }
            append(
                parts,
                RELS,
                "Relationships",
                &format!(r#"<Relationship Id="rLists" Type="{REL}/numbering" Target="numbering.xml"/>"#),
            )?;
            append(
                parts,
                TYPES,
                "Types",
                r#"<Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>"#,
            )?;
            set(
                parts,
                PART,
                format!(r#"{HEAD}<w:numbering xmlns:w="{W}"></w:numbering>"#),
            );
        }
        let src = xml(parts, PART)?;
        let doc = tree(src)?;
        let root = doc.root_element();
        let end = src.rfind("</w:numbering>").ok_or_else(bad)?;
        let tail = root
            .children()
            .find(|c| c.has_tag_name((W, "numIdMacAtCleanup")))
            .map_or(end, |n| n.range().start);
        let at = root
            .children()
            .find(|c| c.has_tag_name((W, "num")))
            .map_or(tail, |n| n.range().start);
        let (mut defs, mut nums) = (String::new(), String::new());
        for kind in ["bullet", "number"] {
            let mut of_kind = self.created.iter().filter(|c| c.1 == kind).peekable();
            let Some(&&(base, ..)) = of_kind.peek() else { continue };
            defs.push_str(&format!(
                r#"<w:abstractNum w:abstractNumId="{base}"><w:multiLevelType w:val="multilevel"/>"#
            ));
            for level in 0..9 {
                let left = (level + 1) * 360;
                let (fmt, label) = if kind == "bullet" {
                    ("bullet", ["•", "◦", "▪"][level % 3].to_owned())
                } else {
                    ("decimal", format!("%{}.", level + 1))
                };
                defs.push_str(&format!(r#"<w:lvl w:ilvl="{level}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="{label}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{left}" w:hanging="300"/></w:pPr></w:lvl>"#));
            }
            defs.push_str("</w:abstractNum>");
            for (id, _, level) in of_kind {
                let start = if kind == "number" {
                    format!(r#"<w:lvlOverride w:ilvl="{level}"><w:startOverride w:val="1"/></w:lvlOverride>"#)
                } else {
                    String::new()
                };
                nums.push_str(&format!(
                    r#"<w:num w:numId="{id}"><w:abstractNumId w:val="{base}"/>{start}</w:num>"#
                ));
            }
        }
        let output = format!(
            "{}{defs}{}{nums}{}",
            &src[..at],
            src.get(at..tail).ok_or_else(bad)?,
            &src[tail..]
        );
        tree(&output)?;
        set(parts, PART, output);
        Ok(())
    }
}
