//! Word may hide text in run properties or through a chain of styles.
//! Keep those bytes in the original package, never in the editing model.
use super::{bad, has, large, tree, xml, Node, Parts, Result, W};
use roxmltree::NodeId;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Styles {
    private: HashSet<String>,
    default_hidden: bool,
}

fn enabled(val: Option<&str>) -> bool {
    !matches!(val, Some("false" | "off" | "0"))
}

fn mark(n: Node<'_, '_>) -> bool {
    n.tag_name().namespace() == Some(W)
        && matches!(n.tag_name().name(), "vanish" | "webHidden" | "specVanish" | "hidden")
        && enabled(n.attribute((W, "val")))
}

impl Styles {
    pub(super) fn read(parts: &Parts) -> Result<Self> {
        let mut styles = Self::default();
        for path in ["word/styles.xml", "word/stylesWithEffects.xml"] {
            if !has(parts, path) {
                continue;
            }
            let src = xml(parts, path)?;
            if src.len() > 8 << 20 {
                return Err(large());
            }
            let doc = tree(src)?;
            let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
            let mut hidden = vec![];
            let mut defaults = HashSet::new();
            for node in doc.root_element().children().filter(Node::is_element) {
                if node.has_tag_name((W, "docDefaults")) && node.descendants().any(mark) {
                    styles.default_hidden = true;
                }
                if !node.has_tag_name((W, "style")) {
                    continue;
                }
                let Some(id) = node.attribute((W, "styleId")) else {
                    continue;
                };
                if node.attribute((W, "default")).is_some_and(|v| enabled(Some(v))) {
                    defaults.insert(id);
                }
                if node.descendants().any(mark) {
                    hidden.push(id);
                }
                for parent in node.children().filter(|n| n.has_tag_name((W, "basedOn"))) {
                    if let Some(base) = parent.attribute((W, "val")) {
                        children.entry(base).or_default().push(id);
                    }
                }
            }
            // Visit each edge once, including cycles in malformed styles.
            let mut seen = HashSet::new();
            while let Some(id) = hidden.pop() {
                if seen.insert(id) {
                    styles.private.insert(id.to_owned());
                    styles.default_hidden |= defaults.contains(id);
                    if let Some(next) = children.remove(id) {
                        hidden.extend(next)
                    }
                }
            }
        }
        Ok(styles)
    }

    pub(super) fn hidden(&self, root: Node<'_, '_>) -> Hidden {
        let mut nodes = HashSet::new();
        if self.default_hidden {
            nodes.insert(root.id());
        }
        for n in root.descendants().filter(Node::is_element) {
            if n.has_tag_name((W, "moveFrom")) {
                nodes.insert(n.id());
                continue;
            }
            let inherited = n.tag_name().namespace() == Some(W)
                && matches!(n.tag_name().name(), "rStyle" | "pStyle" | "tblStyle")
                && n.attribute((W, "val")).is_some_and(|v| self.private.contains(v));
            if mark(n) || inherited {
                let owner = n
                    .ancestors()
                    .find(|p| {
                        p.tag_name().namespace() == Some(W) && matches!(p.tag_name().name(), "r" | "p" | "tr" | "tbl")
                    })
                    .unwrap_or(root);
                nodes.insert(owner.id());
            }
        }
        Hidden(nodes)
    }

    /// The PDF reader has independent style rules. Remove hidden text from its
    /// transient input too, including headers and footnotes outside the body.
    pub(super) fn for_pdf(&self, parts: &mut Parts) -> Result<()> {
        for (path, data) in parts {
            let name = path.to_ascii_lowercase();
            if !name.starts_with("word/") || !name.ends_with(".xml") {
                continue;
            }
            if !matches!(
                name.as_str(),
                "word/document.xml" | "word/comments.xml" | "word/footnotes.xml" | "word/endnotes.xml"
            ) && !name.starts_with("word/header")
                && !name.starts_with("word/footer")
            {
                continue;
            }
            let src = std::str::from_utf8(data).map_err(|_| bad())?;
            let doc = tree(src)?;
            let mask = self.hidden(doc.root_element());
            if mask.0.is_empty() {
                continue;
            }
            let mut clean = String::new();
            let mut at = 0;
            for t in doc.descendants().filter(|t| t.is_text() && mask.contains(*t)) {
                clean.push_str(src.get(at..t.range().start).ok_or_else(bad)?);
                at = t.range().end;
            }
            if at > 0 {
                clean.push_str(&src[at..]);
                tree(&clean)?;
                *data = clean.into_bytes();
            }
        }
        Ok(())
    }
}

pub(super) struct Hidden(HashSet<NodeId>);
impl Hidden {
    pub(super) fn contains(&self, n: Node<'_, '_>) -> bool {
        !self.0.is_empty() && n.ancestors().any(|a| self.0.contains(&a.id()))
    }
}
