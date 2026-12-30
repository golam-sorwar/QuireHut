//! Documents, tables, slides and pages: one file becomes one note named after it.
use super::{page, pdf, pictures, sheets, slides, title, Batch, Draft, Files, MAX};
use crate::{
    data::import::decode_text,
    text::quiet,
    words::{
        flow::{clean, shot, too_long, Flow, Shot, BODY},
        gather,
    },
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ff_core::{FfError, Result};
use std::{
    borrow::Cow,
    io::{Cursor, Read},
};

/// Endings that `Batch::file` reads.
pub(super) const KINDS: [&str; 11] = [
    "docx", "xlsx", "xlsm", "ods", "csv", "tsv", "pptx", "html", "htm", "txt", "pdf",
];
/// What one Office file may unpack to, and all files of an import together.
const UNPACKED: u64 = 256 << 20;
const ROOM: u64 = 1 << 30;

/// How much a package really unpacks to. The sizes it claims say nothing.
fn unpacked(bytes: &[u8]) -> Result<u64> {
    let bad = |_| FfError::damaged("the package");
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(bad)?;
    let mut size = 0;
    for i in 0..zip.len().min(super::ENTRIES) {
        let entry = zip.by_index(i).map_err(bad)?;
        // A damaged part is found when it is needed.
        let mut entry = entry.take(UNPACKED + 1 - size);
        let _ = std::io::copy(&mut entry, &mut std::io::sink());
        size = UNPACKED + 1 - entry.limit();
        if size > UNPACKED {
            return Err(FfError::invalid(
                "This file is too large when it is unpacked. Split it into smaller files first.",
            ));
        }
    }
    Ok(size)
}
fn txt(bytes: &[u8]) -> Result<Flow> {
    let (text, _) = decode_text(bytes, None, &mut vec![])?;
    if text.contains('\0') {
        return Err(FfError::invalid("This file has no readable text."));
    }
    if text.len() > BODY {
        return Err(too_long());
    }
    let text = clean(&text.replace("\r\n", "\n").replace('\r', "\n"));
    let mut out = String::new();
    for line in text.trim_end().split('\n') {
        // Spaces that stand in a row would become one.
        let mut last = ' ';
        let kept: String = line
            .trim_end()
            .replace('\t', "    ")
            .chars()
            .map(|c| {
                let shown = if c == ' ' && last == ' ' { '\u{A0}' } else { c };
                last = c;
                shown
            })
            .collect();
        let words = kept.trim_start_matches('\u{A0}');
        if !words.is_empty() {
            out.push_str(&kept[..kept.len() - words.len()]);
            out.push_str(&quiet(words));
            out.push_str("  ");
        }
        out.push('\n');
    }
    let mut flow = Flow::default();
    flow.count(out.len())?;
    // Nothing is taken from the start, where spaces count too.
    flow.apart(out)?;
    Ok(flow)
}
/// Says why a file can't be read and what helps.
fn reason(e: FfError, kind: &str) -> Result<String> {
    Ok(match e {
        FfError::Cancelled | FfError::WorkerCrashed | FfError::PackMissing { .. } => return Err(e),
        FfError::PasswordRequired | FfError::WrongPassword | FfError::PermissionDenied if kind == "pdf" => {
            "This PDF has a password. Use Remove password first.".into()
        }
        FfError::InvalidRequest { detail } if detail.ends_with('.') && detail.starts_with(char::is_uppercase) => detail,
        FfError::MemoryBudget { .. } => "This file is too large. Split it into smaller files first.".into(),
        _ => format!("This file is damaged or is not a real {} file.", kind.to_uppercase()),
    })
}

impl Batch {
    /// Names the file and says what happened to it.
    pub(super) fn skip_because(&mut self, name: &str, why: &str) {
        if self.skipped.len() < super::ENTRIES {
            self.skipped.push(format!("{}: {why}", super::label(name)));
        }
    }
    pub(super) fn file(&mut self, name: &str, kind: &str, data: &[u8], modified: u64, files: &Files) -> Result<()> {
        let mut flow = match self.flow(name, kind, data, files) {
            Ok(flow) => flow,
            Err(e) => {
                let why = reason(e, kind)?;
                self.skip_because(name, &why);
                return Ok(());
            }
        };
        let text = match flow.text() {
            Ok(text) => text,
            Err(e) => {
                let why = reason(e, kind)?;
                self.skip_because(name, &why);
                return Ok(());
            }
        };
        let mut d = Draft {
            title: title(name),
            modified,
            ..Default::default()
        };
        let mut shots = std::mem::take(&mut flow.shots);
        for c in text.chars() {
            match shot(c).and_then(|i| shots.get_mut(i)) {
                Some(shot) => self.place(&mut d, std::mem::take(shot), &mut flow),
                None => d.text.push(c),
            }
        }
        if d.text.trim().is_empty() {
            self.skip_because(name, "There is nothing in it that a note can hold.");
            return Ok(());
        }
        if let Some(said) = flow.left.said() {
            self.skip_because(name, &said);
        }
        self.finish(d, name)
    }
    fn flow(&mut self, name: &str, kind: &str, data: &[u8], files: &Files) -> Result<Flow> {
        let mut size = 0;
        if matches!(kind, "docx" | "xlsx" | "xlsm" | "ods" | "pptx") {
            if data.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
                return Err(FfError::invalid(
                    "This file has a password or an older format. Open it in its program and save a copy without a password first.",
                ));
            }
            size = unpacked(data)?;
            self.unpacked = self.unpacked.saturating_add(size);
            if self.unpacked > ROOM {
                return Err(FfError::invalid(
                    "There was no room left for this file. Import it on its own.",
                ));
            }
        }
        match kind {
            "docx" => gather::word(data),
            "pptx" => slides::slides(data),
            "html" | "htm" => page::page(data, name, files),
            "pdf" => pdf::pdf(data),
            "txt" => txt(data),
            _ => {
                let mut room = ROOM - self.unpacked;
                let read = sheets::sheets(data, kind, size, &mut room);
                self.unpacked = ROOM - room;
                read
            }
        }
    }
    /// Puts a picture in its place, or says there that one is missing.
    fn place(&mut self, d: &mut Draft, shot: Shot, flow: &mut Flow) {
        let name = super::label(&shot.name);
        let fitted = pictures::fit(&shot.data, &mut self.points);
        let why = match fitted {
            None => "which notes can't show",
            Some(_) if d.pictures.len() >= 100 => "because a note holds 100 pictures",
            Some((_, data)) if self.used + data.len() > MAX => "because all pictures together are too large",
            Some((kind, data)) => {
                self.used += data.len();
                // A copy holds the first picture of a moving one.
                if matches!(data, Cow::Owned(_)) && pictures::moves(&shot.data) {
                    flow.left.add(format!("the movement of {name}"));
                }
                let marker = format!("import-picture-{}", d.pictures.len());
                d.pictures
                    .push(format!("data:image/{kind};base64,{}", STANDARD.encode(&data)));
                d.attach(if shot.label.is_empty() { "Picture" } else { &shot.label }, &marker);
                return;
            }
        };
        flow.left.add(format!("{name}, {why}"));
        d.text.push_str(&if shot.label.is_empty() {
            "(Picture)".to_owned()
        } else {
            format!("(Picture: {})", shot.label)
        });
    }
}
