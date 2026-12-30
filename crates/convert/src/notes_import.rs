//! Read note exports and other files as data. Archive names are only keys in memory. An import
//! cannot fetch an attachment, follow a link on disk or pick an output name.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ff_core::{FfError, Result};
use regex::Regex;
use roxmltree::{Document, Node, ParsingOptions};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    io::{Cursor, Read},
    sync::LazyLock,
};

mod files;
#[cfg(test)]
mod made;
mod page;
mod pdf;
mod pictures;
mod sheets;
mod slides;

const MAX: usize = 32 << 20;
const BODY: usize = 2 << 20;
const IMAGE: usize = 8 << 20;
const COUNT: usize = 2_000;
const ENTRIES: usize = 10_000;

fn large() -> FfError {
    FfError::invalid("Choose a smaller export. Import up to 2,000 notes and 32 MiB at a time.")
}

#[derive(Default, Serialize)]
struct Draft {
    title: String,
    text: String,
    tags: Vec<String>,
    modified: u64,
    pinned: bool,
    pictures: Vec<String>,
    picture_offsets: Vec<usize>,
    links: usize,
    targets: Vec<String>,
}

impl Draft {
    // Store UTF-8 byte positions, never locate a marker by searching the note body.
    fn attach(&mut self, label: &str, marker: &str) {
        self.text.push_str("![");
        self.text.push_str(label);
        self.text.push_str("](");
        self.picture_offsets.push(self.text.len());
        self.text.push_str(marker);
        self.text.push(')');
    }
}

#[derive(Default, Serialize)]
pub struct Batch {
    notes: Vec<Draft>,
    skipped: Vec<String>,
    #[serde(skip)]
    used: usize,
    /// What the Office files so far came to when they were unpacked.
    #[serde(skip)]
    unpacked: u64,
    /// Points of the pictures that were written again.
    #[serde(skip)]
    points: u64,
}

fn date(raw: &str) -> Option<u64> {
    let digits: String = raw.chars().filter(char::is_ascii_digit).take(14).collect();
    if digits.len() < 8 {
        return None;
    }
    let y = digits[..4].parse().ok()?;
    let m = time::Month::try_from(digits[4..6].parse::<u8>().ok()?).ok()?;
    let d = time::Date::from_calendar_date(y, m, digits[6..8].parse().ok()?).ok()?;
    let part = |i| {
        digits
            .get(i..i + 2)
            .and_then(|v| v.parse::<u8>().ok())
            .unwrap_or_default()
    };
    let ms = d
        .with_hms(part(8), part(10), part(12))
        .ok()?
        .assume_utc()
        .unix_timestamp()
        * 1000;
    ms.try_into().ok()
}

fn label(name: &str) -> String {
    name.rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(160)
        .collect()
}
fn title(name: &str) -> String {
    let name = label(name);
    let stem = name.rsplit_once('.').map_or(&*name, |v| v.0);
    stem.rsplit_once(' ')
        .filter(|(_, s)| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .map_or(stem, |v| v.0)
        .to_owned()
}

fn ending(name: &str) -> String {
    name.rsplit('.').next().unwrap_or("").to_ascii_lowercase()
}
/// Takeout adds a page of its own for each Keep note and one to browse them.
fn is_copy(key: &str, all: &[String]) -> bool {
    let Some((stem, _)) = key.rsplit_once('.').filter(|_| ending(key) == "html") else {
        return false;
    };
    // An entry can be named "json" and nothing else. That is no ending.
    let note = |k: &String| {
        let (name, _) = k.rsplit_once('.').filter(|_| ending(k) == "json")?;
        Some(name == stem)
    };
    let browser = label(key) == "archive_browser.html";
    all.iter().filter_map(note).any(|same| browser || same)
}

fn safe(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 1024
        && !key.contains(['\\', ':', '\0'])
        && key.split('/').all(|c| !matches!(c, "" | "." | ".."))
}

type Files = HashMap<String, (Vec<u8>, u64)>;

fn target(name: &str, reference: &str) -> Option<String> {
    let mut decoded = Vec::new();
    let mut it = reference.bytes();
    while let Some(c) = it.next() {
        decoded.push(if c == b'%' {
            let digits = [it.next()?, it.next()?];
            u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 16).ok()?
        } else {
            c
        });
    }
    let leaf = String::from_utf8(decoded).ok()?;
    if !safe(&leaf) {
        return None;
    }
    Some(match name.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{leaf}"),
        None => leaf,
    })
}

impl Batch {
    fn skip(&mut self, s: &str) {
        if self.skipped.len() < ENTRIES {
            self.skipped.push(label(s));
        }
    }

    fn picture(&mut self, d: &mut Draft, data: &[u8], name: &str) -> Result<Option<String>> {
        let kind = match image::guess_format(data) {
            Ok(image::ImageFormat::Png) => "png",
            Ok(image::ImageFormat::Jpeg) => "jpeg",
            Ok(image::ImageFormat::WebP) => "webp",
            _ => {
                self.skip(name);
                return Ok(None);
            }
        };
        if data.len() > IMAGE || d.pictures.len() >= 100 {
            self.skip(name);
            return Ok(None);
        }
        self.used += data.len();
        if self.used > MAX {
            return Err(large());
        }
        let marker = format!("import-picture-{}", d.pictures.len());
        d.pictures
            .push(format!("data:image/{kind};base64,{}", STANDARD.encode(data)));
        Ok(Some(marker))
    }
    fn finish(&mut self, mut d: Draft, name: &str) -> Result<()> {
        if d.title.trim().is_empty() {
            d.title = title(name);
        }
        if d.text.len() > BODY {
            self.skip_because(
                name,
                "This file has more text than a note can hold. Split it into smaller files first.",
            );
            return Ok(());
        }
        if d.title.chars().count() > 240 || d.tags.len() > 100 || d.tags.iter().map(String::len).sum::<usize>() > 32768
        {
            self.skip(name);
            return Ok(());
        }
        self.used += d.text.len() + d.title.len() + d.tags.iter().map(String::len).sum::<usize>();
        if self.used > MAX || self.notes.len() >= COUNT {
            return Err(large());
        }
        d.links = d.text.matches("](").count().saturating_sub(d.pictures.len()) + d.text.matches("[[").count();
        self.notes.push(d);
        Ok(())
    }

    fn markdown(&mut self, name: &str, raw: &str, modified: u64, files: &Files) -> Result<()> {
        static LINKS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(!?)\[([^\]\n]*)\]\(([^)\n]{1,1024})\)").unwrap());
        let mut d = Draft {
            title: title(name),
            modified,
            ..Default::default()
        };
        if let Some(v) = raw.lines().next().and_then(|l| l.strip_prefix("# ")) {
            d.title = v.trim().to_owned();
        }
        for line in raw.lines().take(24) {
            if let Some(tags) = line.strip_prefix("Tags: ").or_else(|| line.strip_prefix("tags: ")) {
                d.tags = tags
                    .trim_matches(['[', ']'])
                    .split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            if let Some(dt) = line
                .strip_prefix("Last edited time: ")
                .or_else(|| line.strip_prefix("modified: "))
            {
                d.modified = date(dt).unwrap_or(modified);
            }
        }
        let mut last = 0;
        for cap in LINKS.captures_iter(raw) {
            let Some(key) = target(name, &cap[3]) else {
                continue;
            };
            let Some((bytes, _)) = files.get(&key) else {
                self.skip(&key);
                continue;
            };
            let m = cap.get(0).unwrap();
            if &cap[1] == "!" {
                let Some(marker) = self.picture(&mut d, bytes, &key)? else {
                    continue;
                };
                d.text.push_str(&raw[last..m.start()]);
                d.attach(&cap[2], &marker);
            } else if key.to_lowercase().ends_with(".md") && d.targets.len() < 100 {
                let alias = std::str::from_utf8(bytes)
                    .ok()
                    .and_then(|s| s.lines().next()?.strip_prefix("# "))
                    .filter(|s| s.len() <= 240)
                    .map_or_else(|| title(&key), |s| s.trim().to_owned());
                d.targets.push(alias.clone());
                d.text.push_str(&raw[last..m.start()]);
                d.text.push_str(&format!("[[{alias}]]"));
            } else {
                continue;
            }
            last = m.end();
        }
        d.text.push_str(&raw[last..]);
        self.finish(d, name)
    }

    fn keep(&mut self, name: &str, raw: &str, files: &Files) -> Result<()> {
        let Ok(v) = serde_json::from_str::<Value>(raw) else {
            self.skip(name);
            return Ok(());
        };
        if !v["textContent"].is_string() && !v["listContent"].is_array() && !v["attachments"].is_array() {
            self.skip(name);
            return Ok(());
        }
        if v["isTrashed"] == true {
            self.skip_because(name, "This note was in the bin.");
            return Ok(());
        }
        let mut d = Draft {
            title: v["title"].as_str().unwrap_or_default().into(),
            text: v["textContent"].as_str().unwrap_or_default().into(),
            modified: v["userEditedTimestampUsec"]
                .as_u64()
                .or_else(|| v["createdTimestampUsec"].as_u64())
                .unwrap_or_default()
                / 1000,
            tags: v["labels"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|l| l["name"].as_str().map(str::to_owned))
                .collect(),
            pinned: v["isPinned"] == true,
            ..Default::default()
        };
        for row in v["listContent"].as_array().into_iter().flatten() {
            if !d.text.is_empty() {
                d.text.push('\n');
            }
            d.text
                .push_str(if row["isChecked"] == true { "- [x] " } else { "- [ ] " });
            d.text.push_str(row["text"].as_str().unwrap_or_default());
        }
        for link in v["annotations"].as_array().into_iter().flatten() {
            if let Some(url) = link["url"]
                .as_str()
                .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
            {
                d.text.push_str(&format!("\n[Link]({url})"));
            }
        }
        for photo in v["attachments"].as_array().into_iter().flatten() {
            let file = photo["filePath"].as_str().unwrap_or("Attachment");
            let Some((bytes, _)) = target(name, file).and_then(|key| files.get(&key)) else {
                self.skip(file);
                continue;
            };
            if let Some(marker) = self.picture(&mut d, bytes, file)? {
                d.text.push_str("\n\n");
                d.attach("Picture", &marker);
            }
        }
        self.finish(d, name)
    }
    fn evernote(&mut self, raw: &str, name: &str) -> Result<()> {
        // Ignore the exported DTD URL. Never expand an external or internal entity.
        let Some((_, body)) = raw.split_once("<en-export") else {
            self.skip(name);
            return Ok(());
        };
        let source = format!("<en-export{body}");
        let options = ParsingOptions {
            nodes_limit: 500_000,
            ..Default::default()
        };
        let Ok(doc) = Document::parse_with_options(&source, options) else {
            self.skip(name);
            return Ok(());
        };
        for n in doc.root_element().children().filter(|n| n.has_tag_name("note")) {
            let field = |tag: &str| {
                n.children()
                    .find(|c| c.has_tag_name(tag))
                    .and_then(|c| c.text())
                    .unwrap_or_default()
            };
            let mut d = Draft {
                title: field("title").to_owned(),
                modified: date(field("updated"))
                    .or_else(|| date(field("created")))
                    .unwrap_or_default(),
                tags: n
                    .children()
                    .filter(|n| n.has_tag_name("tag"))
                    .filter_map(|n| n.text().map(str::to_owned))
                    .collect(),
                ..Default::default()
            };
            let Some((_, content)) = field("content").split_once("<en-note") else {
                self.skip(&d.title);
                continue;
            };
            let source = format!("<en-note{content}").replace("&nbsp;", " ");
            let Ok(body) = Document::parse_with_options(
                &source,
                ParsingOptions {
                    nodes_limit: 100_000,
                    ..Default::default()
                },
            ) else {
                self.skip(&d.title);
                continue;
            };
            en_text(body.root_element(), &mut d.text, true);
            for r in n.children().filter(|n| n.has_tag_name("resource")) {
                let Some(raw) = r.children().find(|c| c.has_tag_name("data")).and_then(|c| c.text()) else {
                    self.skip(&d.title);
                    continue;
                };
                let Ok(bytes) = STANDARD.decode(raw.split_ascii_whitespace().collect::<String>()) else {
                    self.skip(&d.title);
                    continue;
                };
                if let Some(marker) = self.picture(&mut d, &bytes, "Evernote attachment")? {
                    d.text.push_str("\n\n");
                    d.attach("Picture", &marker);
                }
            }
            self.finish(d, name)?;
        }
        Ok(())
    }

    fn one(&mut self, name: &str, data: &[u8], modified: u64, files: &Files) -> Result<()> {
        let kind = ending(name);
        if files::KINDS.contains(&&*kind) {
            return self.file(name, &kind, data, modified, files);
        }
        let Ok(raw) = std::str::from_utf8(data) else {
            self.skip(name);
            return Ok(());
        };
        let raw = raw.trim_start_matches('\u{feff}');
        match &*kind {
            "enex" => self.evernote(raw, name),
            "json" => self.keep(name, raw, files),
            "md" => self.markdown(name, raw, modified, files),
            _ => {
                self.skip(name);
                Ok(())
            }
        }
    }

    /// Reads files that were chosen together, so that notes of one folder find each other.
    pub fn add_all(&mut self, inputs: &[(String, Vec<u8>, u64)]) -> Result<()> {
        let mut beside = Files::new();
        for (name, bytes, modified) in inputs.iter().filter(|i| ending(&i.0) == "md") {
            beside.insert(name.clone(), (bytes.clone(), *modified));
        }
        // Two files with one name can come from different folders. Then nobody can say which one is meant.
        let mut names = std::collections::HashSet::new();
        for (name, ..) in inputs {
            if !names.insert(name) {
                beside.remove(name);
            }
        }
        for (name, bytes, modified) in inputs {
            if ending(name) == "zip" {
                self.add(name, bytes, *modified)?;
            } else {
                self.one(name, bytes, *modified, &beside)?;
            }
        }
        Ok(())
    }
    pub fn add(&mut self, name: &str, bytes: &[u8], modified: u64) -> Result<()> {
        if bytes.len() > MAX {
            return Err(large());
        }
        if !name.to_lowercase().ends_with(".zip") {
            return self.one(name, bytes, modified, &Files::new());
        }
        let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(bytes)) else {
            self.skip(name);
            return Ok(());
        };
        if zip.len() > ENTRIES {
            return Err(large());
        }
        let mut files = Files::new();
        let mut keys = Vec::new();
        let mut left = MAX;
        for i in 0..zip.len() {
            let Ok(entry) = zip.by_index(i) else {
                self.skip(name);
                continue;
            };
            if entry.is_dir() {
                continue;
            }
            let Ok(key) = entry.name().map(|s| s.into_owned()) else {
                self.skip(name);
                continue;
            };
            if !safe(&key) || entry.is_symlink() || files.contains_key(&key) {
                self.skip(&key);
                continue;
            }
            if entry.size() > left as u64 {
                return Err(large());
            }
            let modified = entry
                .last_modified()
                .and_then(|t| {
                    date(&format!(
                        "{:04}{:02}{:02}{:02}{:02}{:02}",
                        t.year(),
                        t.month(),
                        t.day(),
                        t.hour(),
                        t.minute(),
                        t.second()
                    ))
                })
                .unwrap_or_default();
            let mut data = Vec::new();
            let read = entry.take(left as u64 + 1).read_to_end(&mut data);
            left = left.checked_sub(data.len()).ok_or_else(large)?;
            if read.is_err() {
                self.skip(&key);
                continue;
            }
            match &*ending(&key) {
                "md" | "enex" | "json" => keys.push(key.clone()),
                kind if files::KINDS.contains(&kind) => keys.push(key.clone()),
                "jpeg" | "jpg" | "png" | "webp" | "gif" | "bmp" | "tif" | "tiff" => {}
                _ => {
                    self.skip(&key);
                    continue;
                }
            }
            files.insert(key, (data, modified));
        }
        if keys.is_empty() {
            self.skip(name);
        }
        for key in keys.iter().filter(|k| !is_copy(k, &keys)) {
            let (bytes, modified) = &files[key];
            self.one(key, bytes, *modified, &files)?;
        }
        Ok(())
    }

    pub fn answer(self) -> Result<Value> {
        let bytes = serde_json::to_vec(&self).map_err(|_| large())?;
        if bytes.len() > 48 << 20 {
            return Err(large());
        }
        serde_json::from_slice(&bytes).map_err(|_| large())
    }
}

/// The rows of a table as Markdown. A table inside of a cell becomes words of the cell.
fn en_table(table: Node<'_, '_>, out: &mut String) {
    let mut rows: Vec<Vec<String>> = vec![];
    let mut pending = vec![table];
    while let Some(n) = pending.pop() {
        match n.tag_name().name() {
            "tr" => {
                let cells = n.children().filter(|c| matches!(c.tag_name().name(), "td" | "th"));
                let words = |c| {
                    let mut text = String::new();
                    en_text(c, &mut text, false);
                    text.split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .replace('|', "\\|")
                };
                rows.push(cells.map(words).collect());
            }
            _ => pending.extend(n.children().filter(Node::is_element).rev()),
        }
    }
    let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
    // One long row among many short ones would become far more text than the file has.
    if wide == 0 || rows.len() * wide > 200_000 {
        for row in rows {
            out.push('\n');
            out.push_str(&row.join(" | "));
        }
        out.push('\n');
        return;
    }
    out.push_str("\n\n");
    for (i, mut row) in rows.into_iter().enumerate() {
        row.resize(wide, String::new());
        out.push_str(&format!("| {} |\n", row.join(" | ")));
        if i == 0 {
            out.push_str(&format!("|{}\n", " --- |".repeat(wide)));
        }
    }
    out.push('\n');
}
fn en_text(root: Node<'_, '_>, out: &mut String, tables: bool) {
    let mut pending = vec![(false, root)];
    while let Some((close, n)) = pending.pop() {
        if !close {
            if tables && n.has_tag_name("table") {
                en_table(n, out);
                continue;
            }
            pending.push((true, n));
            pending.extend(n.children().rev().map(|child| (false, child)));
        }
        match close {
            false if n.is_text() => out.push_str(n.text().unwrap_or_default()),
            false if n.has_tag_name("en-todo") => out.push_str(if n.attribute("checked") == Some("true") {
                "- [x] "
            } else {
                "- [ ] "
            }),
            true if n.has_tag_name("a") => {
                if let Some(s) = n
                    .attribute("href")
                    .filter(|s| s.starts_with("https://") || s.starts_with("http://") || s.starts_with("evernote:"))
                {
                    out.push_str(&format!(" [Link]({s})"));
                }
            }
            true if matches!(n.tag_name().name(), "div" | "p" | "br" | "li" | "td" | "th") => out.push('\n'),
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    const PHOTO: &[u8] = b"\x89PNG\r\n\x1a\n";
    pub(super) fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }
    #[test]
    fn zip_names_cannot_escape_and_unreadable_entries_are_reported() {
        let mut b = Batch::default();
        b.add(
            "pages.zip",
            &archive(&[
                (
                    "School/Room.md",
                    b"# Room\nTags: room, school\n[page](Other%20note.md)\n![Table](Photo.png)",
                ),
                ("School/Other note.md", b"# Second"),
                ("School/Photo.png", PHOTO),
                ("../do-not-write.md", b"unsafe"),
                ("Other.json", b"{"),
                ("Bad.md", b"\xff"),
            ]),
            0,
        )
        .unwrap();
        assert_eq!(b.notes.len(), 2);
        let note = &b.notes[0];
        assert_eq!(note.targets, ["Second"]);
        assert_eq!(note.tags, ["room", "school"]);
        assert_eq!(note.pictures.len(), 1);
        assert!(note.text.contains("[[Second]]"));
        assert_eq!(b.skipped.len(), 3);
    }
    #[test]
    fn picture_offsets_distinguish_attachments_from_literal_marker_text() {
        let mut batch = Batch::default();
        let data = archive(&[
            (
                "Note.md",
                "Café [before](import-picture-0) ![Near](Photo.png) [after](import-picture-0)".as_bytes(),
            ),
            (
                "Other.json",
                br#"{"textContent":"[example](import-picture-0)","attachments":[{"filePath":"Photo.png"}]}"#,
            ),
            ("Photo.png", PHOTO),
        ]);
        batch.add("notes.zip", &data, 0).unwrap();
        assert_eq!(batch.notes.len(), 2);
        for (n, title) in batch.notes.iter().zip(["Near", "Picture"]) {
            let at = n.text.find(&format!("![{title}](import-picture-0)")).unwrap() + title.len() + 4;
            assert_eq!(n.picture_offsets, [at]);
        }
    }

    #[test]
    fn an_entry_named_only_json_does_not_stop_an_import() {
        let mut batch = Batch::default();
        let files: [(&str, &[u8]); 4] = [
            ("json", b"{}"),
            ("Page.html", b"<p>Kept</p>"),
            ("Keep.json", br#"{"textContent":"Note"}"#),
            ("Keep.html", b"<p>Note</p>"),
        ];
        batch.add("notes.zip", &archive(&files), 0).unwrap();
        let texts: Vec<_> = batch.notes.iter().map(|n| n.text.as_str()).collect();
        // The page beside a Keep note is still known as its copy.
        assert_eq!(texts, ["Kept", "Note"]);
        assert_eq!(batch.skipped, ["json"]);
    }

    #[test]
    fn notes_that_were_chosen_together_find_each_other() {
        let mut batch = Batch::default();
        let file = |name: &str, text: &str| (name.to_owned(), text.as_bytes().to_vec(), 0);
        let mut files = vec![
            file("A.md", "# First\nSee [b](B.md)."),
            file("B.md", "Back to [a](A.md) and [none](C.md)."),
        ];
        batch.add_all(&files).unwrap();
        assert_eq!(batch.notes[0].text, "# First\nSee [[B]].");
        assert_eq!(batch.notes[1].text, "Back to [[First]] and [none](C.md).");
        assert_eq!(batch.skipped, ["C.md"]);
        // Nobody can say which of two files with one name is meant.
        files.push(file("B.md", "Another"));
        let mut batch = Batch::default();
        batch.add_all(&files).unwrap();
        assert_eq!(batch.notes.len(), 3);
        assert_eq!(batch.notes[0].text, "# First\nSee [b](B.md).");
    }

    #[test]
    fn a_table_from_evernote_stays_a_table_and_a_note_from_the_bin_stays_there() {
        let body = |inner: &str| {
            format!("<en-export><note><title>T</title><content><![CDATA[<en-note>{inner}</en-note>]]></content></note></en-export>")
        };
        let mut batch = Batch::default();
        let table = "<div>Prices</div><table><tbody><tr><td><div>1</div></td><td>2|3</td></tr><tr><td>Tea <table><tr><td>in</td><td>side</td></tr></table></td></tr></tbody></table><div>End</div>";
        batch.add("a.enex", body(table).as_bytes(), 0).unwrap();
        assert_eq!(
            batch.notes[0].text.trim(),
            "Prices\n\n\n| 1 | 2\\|3 |\n| --- | --- |\n| Tea in side |  |\n\nEnd"
        );
        // A wide row and many short ones do not become a table of all their cells.
        let hostile = format!(
            "<table><tr>{}</tr>{}</table>",
            "<td/>".repeat(20_000),
            "<tr><td>1</td></tr>".repeat(20_000)
        );
        let mut batch = Batch::default();
        batch.add("a.enex", body(&hostile).as_bytes(), 0).unwrap();
        assert!(batch.notes.iter().all(|n| n.text.len() < 200_000));

        let mut batch = Batch::default();
        batch
            .add("Old.json", br#"{"textContent":"Gone","isTrashed":true}"#, 0)
            .unwrap();
        assert!(batch.notes.is_empty());
        assert_eq!(batch.skipped, ["Old.json: This note was in the bin."]);
    }

    #[test]
    fn import_one_thousand_from_each_source() {
        let mut ever =
            String::from("<?xml version=\"1.0\"?><!DOCTYPE en-export SYSTEM \"https://invalid.invalid\"><en-export>");
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let mut pages = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..1000 {
            ever.push_str(&format!(r#"<note><title>Note {i}</title><created>20240229T100000Z</created><tag>group</tag><content><![CDATA[<en-note><div><en-todo checked="true"/>Task <a href="https://example.test">Test</a></div></en-note>]]></content><resource><data encoding="base64">{}</data></resource></note>"#,STANDARD.encode(PHOTO)));
            zip.start_file(
                format!("Takeout/Keep/{i}.json"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"{"title":"Room","labels":[{"name":"group"}],"listContent":[{"text":"Task","isChecked":true}],"attachments":[{"filePath":"photo.png"}],"createdTimestampUsec":1709200800000000}"#).unwrap();
            pages
                .start_file(format!("Takeout/Keep/{i}.md"), zip::write::SimpleFileOptions::default())
                .unwrap();
            pages
                .write_all(b"# Meeting\nTags: group\nmodified: 2024-02-29 10:00:00\n- [x] Task\n![Room](photo.png)")
                .unwrap();
        }
        for z in [&mut zip, &mut pages] {
            z.start_file("Takeout/Keep/photo.png", zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(PHOTO).unwrap();
        }
        ever.push_str("</en-export>");
        for (name, data) in [
            ("notes.enex", ever.into_bytes()),
            ("keep.zip", zip.finish().unwrap().into_inner()),
            ("pages.zip", pages.finish().unwrap().into_inner()),
        ] {
            let mut b = Batch::default();
            b.add(name, &data, 0).unwrap();
            assert!(b.skipped.is_empty());
            assert_eq!(b.notes.len(), 1000);
            for n in b.notes {
                assert_eq!(n.tags, ["group"]);
                assert_eq!(n.pictures.len(), 1);
                assert_eq!(n.picture_offsets, [n.text.find("import-picture-0").unwrap()]);
                assert!(n.text.contains("- [x] Task"));
                assert_eq!(n.modified, 1709200800000);
            }
        }
    }
}
