//! What a list says about a note without opening it: a line to know it by, its first picture and its open tasks.
use super::{is_id, NoteFile};
use serde::Serialize;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Fact {
    #[serde(skip_serializing_if = "Option::is_none")]
    picture: Option<String>,
    #[serde(skip_serializing_if = "no")]
    open: usize,
    #[serde(skip_serializing_if = "no")]
    done: usize,
    /// The words around what was searched for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) hit: Option<String>,
}
fn no(n: &usize) -> bool {
    *n == 0
}
impl Fact {
    pub(super) fn of(note: &NoteFile) -> Option<Self> {
        let mut fact = Self {
            picture: picture(&note.text),
            ..Self::default()
        };
        let mut fence = Fence::default();
        for line in note.text.split(['\n', '\r']) {
            if fence.holds(line) {
                continue;
            }
            match task(line) {
                Some(true) => fact.done += 1,
                Some(false) => fact.open += 1,
                None => {}
            }
        }
        (fact != Self::default()).then_some(fact)
    }
}

/// Follows where code starts and ends, so that nothing in it is taken for a task or a link. The page has the same rules
/// in src/notes/code.ts.
#[derive(Default)]
pub(super) struct Fence {
    mark: String,
    /// How many quotes it stands in. It ends with them.
    quotes: usize,
}
/// A line without the signs of up to so many quotes, and how many there were.
fn unquoted(line: &str, most: usize) -> (usize, &str) {
    let (mut count, mut rest) = (0, line);
    while let Some(inner) = rest.trim_start().strip_prefix('>').filter(|_| count < most) {
        (count, rest) = (count + 1, inner);
    }
    (count, rest)
}
/// A line without the sign of a list item.
fn unlisted(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let rest = match line.strip_prefix(['-', '*', '+']) {
        Some(rest) => rest,
        None => {
            let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
            (rest.len() < line.len()).then(|| rest.strip_prefix(['.', ')']))??
        }
    };
    rest.starts_with([' ', '\t']).then_some(rest)
}
impl Fence {
    /// Whether a line is code or one of the lines around it.
    pub(super) fn holds(&mut self, line: &str) -> bool {
        if !self.mark.is_empty() {
            let (quotes, words) = unquoted(line, self.quotes);
            if quotes == self.quotes {
                let rest = words.trim_start().strip_prefix(self.mark.as_str());
                if rest.is_some_and(|r| r.trim_start_matches(&self.mark[..1]).trim().is_empty()) {
                    self.mark.clear();
                }
                return true;
            }
            self.mark.clear();
        }
        let (mut quotes, mut words) = unquoted(line, usize::MAX);
        while let Some(rest) = unlisted(words) {
            let (more, rest) = unquoted(rest, usize::MAX);
            (quotes, words) = (quotes + more, rest);
        }
        let words = words.trim_start();
        let sign = if words.starts_with("```") { '`' } else { '~' };
        let rest = words.trim_start_matches(sign);
        let size = words.len() - rest.len();
        // Three ticks with more ticks behind them are code within a line.
        if size < 3 || (sign == '`' && rest.contains('`')) {
            return false;
        }
        (self.mark, self.quotes) = (words[..size].to_owned(), quotes);
        true
    }
}

/// Where code stands within a line. It ends with as many ticks as it starts with, and a tick alone is only a tick.
pub(super) fn spans(line: &str) -> Vec<std::ops::Range<usize>> {
    let bytes = line.as_bytes();
    let mut runs = vec![];
    let mut i = 0;
    while i < bytes.len() {
        let from = i;
        while bytes.get(i) == Some(&b'`') {
            i += 1;
        }
        if i > from {
            runs.push((from, i));
        } else {
            i += 1;
        }
    }
    let mut ends: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
    for (n, (from, to)) in runs.iter().enumerate() {
        ends.entry(to - from).or_default().push(n);
    }
    let mut found = vec![];
    let mut n = 0;
    while let Some((mut from, to)) = runs.get(n).copied() {
        // A backslash takes the meaning from the first tick, but only outside of code.
        if bytes[..from].iter().rev().take_while(|b| **b == b'\\').count() % 2 == 1 {
            from += 1;
        }
        let end = ends
            .get(&(to - from))
            .and_then(|same| same.get(same.partition_point(|other| *other <= n)));
        match end {
            Some(end) if to > from => {
                found.push(from..runs[*end].1);
                n = end + 1;
            }
            _ => n += 1,
        }
    }
    found
}

/// Whether a line is a task, and whether it is done. The board reads the same lines (src/notes/board/tasks.ts).
fn task(line: &str) -> Option<bool> {
    let rest = unlisted(line)?;
    let words = rest.trim_start();
    let (done, words) = if let Some(words) = words.strip_prefix("[ ]") {
        (false, words)
    } else {
        (true, words.strip_prefix("[x]").or_else(|| words.strip_prefix("[X]"))?)
    };
    (words.starts_with(char::is_whitespace) && !words.trim().is_empty()).then_some(done)
}

/// The first picture that is kept beside the notes. A picture from anywhere else is never looked for.
fn picture(text: &str) -> Option<String> {
    pictures(text, 50).next().map(str::to_owned)
}

pub(super) fn pictures(text: &str, limit: usize) -> impl Iterator<Item = &str> {
    const START: &str = "](assets/";
    text.match_indices(START).take(limit).filter_map(|(at, _)| {
        let rest = &text[at + START.len()..];
        let end = rest
            .as_bytes()
            .iter()
            .take(38)
            .position(|c| matches!(c, b')' | b' ' | b'\n'))?;
        let name = &rest[..end];
        let (id, ext) = name.split_once('.')?;
        (is_id(id) && matches!(ext, "png" | "jpeg" | "webp")).then(|| &text[at + 2..at + START.len() + end])
    })
}

/// The words of a line without the Markdown signs around them. Links leave their words, pictures leave nothing.
fn words(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find("](") {
        let (before, after) = rest.split_at(at);
        match before.rfind('[') {
            Some(open) => {
                let picture = before[..open].ends_with('!');
                out.push_str(&before[..open - usize::from(picture)]);
                if !picture {
                    out.push_str(&before[open + 1..]);
                }
            }
            None => out.push_str(before),
        }
        rest = after.find(')').map_or("", |end| &after[end + 1..]);
    }
    out.push_str(rest);
    // A link to a note can have words of its own, which are the ones that are read.
    while let Some(at) = out.find("[[") {
        let end = out[at..].find("]]").map_or(out.len(), |n| at + n);
        let from = out[at..end].find('|').map_or(at + 2, |n| at + n + 1);
        out.replace_range(at..from, "");
    }
    let out = out.replace("**", "").replace("[[", "").replace("]]", "");
    let out = out.replace("~~", "").replace("==", "").replace(['*', '`', '|'], " ");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first line that says more than the title does.
pub(super) fn glance(title: &str, text: &str) -> String {
    let mut first = String::new();
    for line in below(text).lines() {
        let line = line.trim().trim_start_matches(['#', '>']).trim_start();
        let line = ["- ", "* ", "+ "]
            .iter()
            .find_map(|m| line.strip_prefix(m))
            .unwrap_or(line);
        let line = ["[ ] ", "[x] ", "[X] "]
            .iter()
            .find_map(|m| line.strip_prefix(m))
            .unwrap_or(line);
        // The cut comes first, so that a line of many megabytes costs no more than a short one.
        let line: String = line.chars().take(200).collect();
        let words = words(&line);
        if !words.chars().any(char::is_alphanumeric) {
            continue;
        }
        let words: String = words.chars().take(160).collect();
        if words != title.trim() {
            return words;
        }
        first = words;
    }
    first
}

/// The text below the properties that other programs write at the top of a file.
fn below(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) else {
        return text;
    };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        at += line.len();
        if line.trim_end() == "---" {
            return &rest[at..];
        }
    }
    text
}

/// The words around the first place that has what was searched for, which comes in small letters.
pub(super) fn hit(title: &str, text: &str, query: &str) -> Option<String> {
    let find = |s: &str| {
        let low = s.to_lowercase();
        low.find(query).map(|at| low[..at].chars().count())
    };
    text.lines().find_map(|line| {
        let at = find(line)?;
        let near: String = line.chars().skip(at.saturating_sub(300)).take(700).collect();
        let clean = words(near.trim().trim_start_matches(['#', '>', '-', '+']));
        // What was found can be part of the signs, for example the address of a link.
        let (near, at) = match find(&clean) {
            Some(at) => (clean, at),
            None => (near.trim().to_owned(), find(near.trim())?),
        };
        if near == title.trim() {
            return None;
        }
        // Lists are narrow, so only a few words stand before it, and the first of them is a whole one.
        // A long word, such as an address, is cut only when it is longer than the room there was.
        let start = |back: usize| {
            let from = at.saturating_sub(back);
            let space = near.chars().skip(from).take(at - from).position(char::is_whitespace);
            (from == 0).then_some(0).or(space.map(|n| from + n + 1))
        };
        let from = start(14).or_else(|| start(30)).unwrap_or_else(|| at.saturating_sub(30));
        let some: String = near.chars().skip(from).take(160).collect();
        Some(if from > 0 { format!("…{some}") } else { some })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_known_by_its_first_line_after_the_title() {
        for (title, text, want) in [
            (
                "Garden",
                "# Garden\n\nWhat to do *before* spring.",
                "What to do before spring.",
            ),
            ("Garden", "# Garden\n", "Garden"),
            ("Shopping", "- [ ] **Milk** and [[Bread]]", "Milk and Bread"),
            ("Hours", "| --- | ---: |\n| Work | 6 |", "Work 6"),
            ("Mine", "snake_case stays", "snake_case stays"),
            ("Empty", "\n---\n", ""),
            (
                "Trip",
                "# Trip\n![Picture](assets/a.png)\nSee [the ==map==](map.md) ~~now~~",
                "See the map now",
            ),
            ("Rain", "---\ntitle: Rain\n---\n\nVery wet", "Very wet"),
            ("Way", "by the [[Wall|old wall]] | [[Gate]] [[", "by the old wall Gate"),
            ("Cut", "a [link](never closed", "a link"),
            ("Signs", "](x) one ]( [a", "one"),
        ] {
            assert_eq!(glance(title, text), want);
        }
        assert_eq!(glance("", &"ż".repeat(5_000_000)).chars().count(), 160);
    }

    #[test]
    fn tasks_and_the_first_own_picture_are_known_without_opening_a_note() {
        let id = "a".repeat(32);
        let text = format!(
            "- [ ] one\n  2) [x] two\n- [ ]\n-[ ] no\n```\n- [ ] code\n```\n![x](http://a.b/c.png)\n![y](assets/../{id}.png)\n![z](assets/{id}.png)"
        );
        let note = NoteFile {
            id: id.clone(),
            title: String::new(),
            text,
            tags: vec![],
            pinned: false,
            links: vec![],
            revision: String::new(),
            modified: 0,
        };
        let fact = Fact::of(&note).unwrap();
        assert_eq!((fact.open, fact.done), (1, 1));
        assert_eq!(fact.picture, Some(format!("assets/{id}.png")));
        let tasks = |text: &str| {
            let note = NoteFile {
                text: text.into(),
                ..note.clone()
            };
            Fact::of(&note).map_or(0, |f| f.open)
        };
        assert_eq!(tasks("```code``` one\n- [ ] a"), 1);
        assert_eq!(tasks("- ```\n  - [ ] no\n  ```\n- [ ] a"), 1);
        assert_eq!(tasks("> ```\n> - [ ] no\n- [ ] a"), 1);
    }

    #[test]
    fn a_hit_is_shown_with_the_words_around_it() {
        assert_eq!(hit("", "one\n- **Two** three", "two").unwrap(), "Two three");
        let long = format!("{} Needle {}", "ab ".repeat(2000), "cd ".repeat(2000));
        let found = hit("", &long, "needle").unwrap();
        assert!(found.starts_with('…') && found.contains("Needle") && found.chars().count() < 170);
        assert_eq!(
            hit("", "[shop](https://a.example/tea)", "example").unwrap(),
            "[shop](https://a.example/tea)"
        );
        assert_eq!(hit("", "one", "two"), None);
        assert_eq!(
            hit("Tea time", "# Tea time\nSome words about the tea", "tea").unwrap(),
            "…about the tea"
        );
    }
}
