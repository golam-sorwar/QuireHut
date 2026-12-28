//! A note keeps being found by the notes that name it after it gets another title.
use super::{facts::Fence, *};

#[derive(Default, Serialize)]
pub(super) struct Relinked {
    /// The notes whose words changed.
    changed: Vec<String>,
    /// How many could not be changed. Their links keep the old title.
    failed: usize,
}
fn plain(s: &str) -> String {
    s.trim().to_lowercase()
}
/// The title in a link, without the heading and the other words it can have.
fn name_of(link: &str) -> &str {
    &link[..link.find(['|', '#']).unwrap_or(link.len())]
}

/// Changes the title in every link of a text that names the note. Code stays as it is.
fn renamed(text: &str, from: &str, to: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut fence = Fence::default();
    let mut any = false;
    for line in text.split_inclusive('\n') {
        if fence.holds(line) {
            out.push_str(line);
            continue;
        }
        let mut rest = line;
        let mut ticks = 0;
        while let Some(mut at) = rest.find("[[") {
            while rest[at + 2..].starts_with('[') {
                at += 1;
            }
            let (before, inner) = (&rest[..at + 2], &rest[at + 2..]);
            ticks += before.matches('`').count();
            out.push_str(before);
            rest = inner;
            let Some(end) = inner.find([']', '[', '\n', '\r']) else {
                break;
            };
            let name = name_of(&inner[..end]);
            if ticks % 2 == 0 && inner[end..].starts_with("]]") && plain(name) == from {
                out.push_str(to);
                rest = &inner[name.len()..];
                any = true;
            }
        }
        out.push_str(rest);
    }
    any.then_some(out)
}

impl Book {
    pub(super) fn relink(&mut self, id: &str, from: &str, to: &str) -> Result<Relinked> {
        let mut done = Relinked::default();
        let (old, to) = (plain(from), to.trim());
        let unfit = |s: &str| s.is_empty() || s.chars().count() > 240 || s.contains(['[', ']', '|', '#', '\n', '\r']);
        if unfit(&old) || unfit(to) || old == plain(to) && from.trim() == to {
            return Ok(done);
        }
        self.current(id)?;
        // Another note with the old title is what a link without a known target can mean as well.
        let shared = self
            .cache
            .iter()
            .any(|(other, e)| other != id && !e.deleted && plain(&e.preview.title) == old);
        let sign = "[[";
        let ids: Vec<String> = self
            .cache
            .iter()
            .filter(|(other, e)| *other != id && !e.deleted && e.search.contains(sign) && e.search.contains(&old))
            .map(|(other, _)| other.clone())
            .collect();
        for other in ids {
            match self.relink_one(&other, id, &old, to, shared) {
                Ok(true) => done.changed.push(other),
                Ok(false) => {}
                Err(_) => done.failed += 1,
            }
        }
        done.changed.sort();
        Ok(done)
    }

    fn relink_one(&mut self, other: &str, id: &str, old: &str, to: &str, shared: bool) -> Result<bool> {
        let (_, _, mut note) = self.current(other)?;
        // A link that was found once says in the header which note it means.
        let mut known = None;
        for raw in &mut note.links {
            let Ok(mut link) = serde_json::from_str::<serde_json::Value>(raw) else {
                continue;
            };
            let Some(alias) = link["alias"].as_str().map(str::to_owned) else {
                continue;
            };
            if link["version"] != 1 || plain(name_of(&alias)) != old {
                continue;
            }
            let own = link["note"] == id;
            known = Some(known.unwrap_or(false) || own);
            if own {
                link["alias"] = format!("{to}{}", &alias[name_of(&alias).len()..]).into();
                *raw = link.to_string();
            }
        }
        if !known.unwrap_or(!shared) {
            return Ok(false);
        }
        let Some(text) = renamed(&note.text, old, to) else {
            return Ok(false);
        };
        note.text = text;
        self.save(note)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::renamed;
    #[test]
    fn a_new_title_reaches_every_link_and_leaves_other_text_alone() {
        let text =
            "[[Old]] [[ old |the plan]]\r\n[[Old#Day]] [[Older]] `[[Old]]` [Old] [[Old\n```\n[[Old]]\n```\n[[[Old]]]";
        assert_eq!(
            renamed(text, "old", "New").unwrap(),
            "[[New]] [[New|the plan]]\r\n[[New#Day]] [[Older]] `[[Old]]` [Old] [[Old\n```\n[[Old]]\n```\n[[[New]]]"
        );
        assert_eq!(renamed("nothing [[here]]", "old", "New"), None);
    }
}
