//! A note keeps being found by the notes that name it after it gets another title.
use super::{
    facts::{spans, Fence},
    *,
};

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
        let code = if line.contains("[[") { spans(line) } else { vec![] };
        let (mut done, mut look) = (0, 0);
        while let Some(at) = line[look..].find("[[") {
            let mut at = look + at;
            if let Some(span) = code.iter().find(|c| c.contains(&at)) {
                look = span.end;
                continue;
            }
            while line[at + 2..].starts_with('[') {
                at += 1;
            }
            let inner = &line[at + 2..];
            look = at + 2;
            let Some(end) = inner.find([']', '[', '\n', '\r']) else {
                break;
            };
            let name = name_of(&inner[..end]);
            if inner[end..].starts_with("]]") && plain(name) == from {
                out.push_str(&line[done..look]);
                out.push_str(to);
                done = look + name.len();
                any = true;
            }
        }
        out.push_str(&line[done..]);
    }
    any.then_some(out)
}

/// The link in a line of the header that says which note it means.
fn aimed(raw: &str) -> Option<serde_json::Value> {
    let link: serde_json::Value = serde_json::from_str(raw).ok()?;
    (link["version"] == 1 && link["note"].is_string()).then_some(link)
}
/// Lets links that say in the header which note they mean go to its new id.
pub(super) fn point(links: &mut [String], ids: &HashMap<String, String>) -> bool {
    let mut any = false;
    for raw in links {
        let Some(mut link) = aimed(raw) else { continue };
        if let Some(to) = link["note"].as_str().and_then(|from| ids.get(from)) {
            link["note"] = to.as_str().into();
            *raw = link.to_string();
            any = true;
        }
    }
    any
}

impl Book {
    /// After its first save a note has another id. A link that cannot be changed now still finds the note by its title.
    /// One look over the notebook serves all notes that got one.
    pub(super) fn point_links(&mut self, moved: &HashMap<String, String>) {
        let aims = |raw: &String| aimed(raw).is_some_and(|l| l["note"].as_str().is_some_and(|n| moved.contains_key(n)));
        let ids: Vec<String> = self
            .cache
            .iter()
            .filter(|(_, e)| !e.deleted && e.preview.links.iter().any(aims))
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            if let Ok((_, _, mut note)) = self.current(&id) {
                if point(&mut note.links, moved) {
                    let _ = self.save(note);
                }
            }
        }
    }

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
                Ok(Some(id)) => done.changed.push(id),
                Ok(None) => {}
                Err(_) => done.failed += 1,
            }
        }
        done.changed.sort();
        Ok(done)
    }

    fn relink_one(&mut self, other: &str, id: &str, old: &str, to: &str, shared: bool) -> Result<Option<String>> {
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
            return Ok(None);
        }
        let Some(text) = renamed(&note.text, old, to) else {
            return Ok(None);
        };
        note.text = text;
        Ok(Some(self.save(note)?.id))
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
        for (text, want) in [
            ("it`s [[Old]] here", Some("it`s [[New]] here")),
            ("``[[Old]]`` and ``a ` [[Old]]``", None),
            ("`` ` [[Old]] ` `` [[Old]]", Some("`` ` [[Old]] ` `` [[New]]")),
            ("\\`[[Old]]\\`", Some("\\`[[New]]\\`")),
            (
                "> ```\n> [[Old]]\n> ```\n> [[Old]]",
                Some("> ```\n> [[Old]]\n> ```\n> [[New]]"),
            ),
            ("> ```\n> [[Old]]\n[[Old]]", Some("> ```\n> [[Old]]\n[[New]]")),
            ("```code``` one\n[[Old]]", Some("```code``` one\n[[New]]")),
            (
                "- ```\n  [[Old]]\n  ```\n- [[Old]]",
                Some("- ```\n  [[Old]]\n  ```\n- [[New]]"),
            ),
            ("```\n``` js\n[[Old]]", None),
            ("```\n> ```\n[[Old]]", None),
        ] {
            assert_eq!(renamed(text, "old", "New").as_deref(), want, "{text}");
        }
    }
}
