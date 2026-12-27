//! Preserve existing numbering and add native nine-level lists for new items.
use super::{append, bad, has, rels, set, tree, xml, Node, Parts, Result, HEAD, REL, RELS, TYPES, W};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct List {
    pub kind: String,
    pub level: u8,
}

const PART: &str = "word/numbering.xml";

#[derive(Default)]
pub(super) struct Lists {
    definitions: HashMap<u32, u32>,
    types: HashMap<(u32, u8), String>,
    highest: u32,
    created: HashMap<String, u32>,
}

fn val(n: Node<'_, '_>, name: &str) -> Option<String> {
    n.children()
        .find(|c| c.has_tag_name((W, name)))?
        .attribute((W, "val"))
        .map(str::to_owned)
}

impl Lists {
    pub(super) fn read(parts: &Parts) -> Result<Self> {
        let mut lists = Self::default();
        if !has(parts, PART) {
            return Ok(lists);
        }
        let doc = tree(xml(parts, PART)?)?;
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
                }
            }
        }
        Ok(lists)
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
            let kind = self
                .definitions
                .get(&id)
                .and_then(|key| self.types.get(&(*key, level)))
                .cloned()
                .unwrap_or_else(|| "number".into());
            return Some(List { kind, level });
        }
        let name = val(p, "pStyle")?;
        for (prefix, kind) in [("ListBullet", "bullet"), ("ListNumber", "number")] {
            if let Some(suffix) = name.strip_prefix(prefix) {
                return Some(List {
                    kind: kind.into(),
                    level: suffix.parse::<u8>().unwrap_or(1).saturating_sub(1).min(8),
                });
            }
        }
        None
    }
    pub(super) fn change(&mut self, n: Option<Node<'_, '_>>, desired: Option<&List>) -> Result<Option<String>> {
        if n.and_then(|p| self.get(p)).as_ref() == desired {
            return Ok(None);
        }
        let Some(list) = desired else {
            return Ok(Some("<w:numPr><w:numId w:val=\"0\"/></w:numPr>".into()));
        };
        if list.level > 8 || !matches!(list.kind.as_str(), "number" | "bullet") || self.highest > 2_000_000_000 {
            return Err(bad());
        }
        let next = self.highest + self.created.len() as u32 + 1;
        let id = self.created.entry(list.kind.clone()).or_insert(next);
        Ok(Some(format!(
            r#"<w:numPr><w:ilvl w:val="{}"/><w:numId w:val="{id}"/></w:numPr>"#,
            list.level
        )))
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
        let mut created: Vec<_> = self.created.into_iter().collect();
        created.sort_by_key(|(_, id)| *id);
        for (kind, id) in created {
            defs.push_str(&format!(
                r#"<w:abstractNum w:abstractNumId="{id}"><w:multiLevelType w:val="multilevel"/>"#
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
            nums.push_str(&format!(
                r#"<w:num w:numId="{id}"><w:abstractNumId w:val="{id}"/></w:num>"#
            ));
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
