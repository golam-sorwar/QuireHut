//! What the toolbar shows about a download, and which names a file may get.
use super::backend::public_destination;
use tauri::Url;

pub(super) const WRITE_ERROR: &str = "Could not save this file. Choose a new name in a writable local folder.";
pub(super) const INCOMPLETE: &str = "The download was interrupted or could not be verified. No copy was saved.";

#[derive(Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Phase {
    #[cfg_attr(
        not(target_os = "linux"),
        expect(dead_code, reason = "Only on Linux does the person choose a place first")
    )]
    Choosing,
    Receiving,
    #[cfg_attr(
        not(target_os = "linux"),
        expect(dead_code, reason = "Only on Linux is the file read again before it gets its name")
    )]
    Verifying,
    Done,
    Failed,
    Cancelled,
}

#[derive(serde::Serialize)]
pub(super) struct Status {
    pub phase: Phase,
    pub origin: String,
    pub name: String,
    pub bytes: u64,
    pub total: Option<u64>,
    pub message: &'static str,
}

pub(super) fn safe(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 255 // NAME_MAX on Linux file systems
        || name.trim() != name
        || name.starts_with(['.', '-'])
        || name.ends_with('.')
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(|c| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'))
    {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    let stem = lower.split('.').next().unwrap_or_default().trim_end();
    !matches!(stem, "con" | "nul" | "aux" | "prn")
        && !matches!(
            stem.as_bytes(),
            [b'c', b'o', b'm', b'1'..=b'9'] | [b'l', b'p', b't', b'1'..=b'9']
        )
        && ![".desktop", ".directory", ".lnk", ".url"]
            .iter()
            .any(|suffix| lower.ends_with(suffix))
}

pub(super) fn suggested(raw: &str) -> String {
    if safe(raw) {
        raw.to_owned()
    } else {
        "download.bin".into()
    }
}

/// The site that a file comes from. A page can also make a file itself, which then belongs to the site of the page.
pub(super) fn source(uri: &str, page: &str) -> Option<String> {
    let url = Url::parse(uri).ok()?;
    let site = if matches!(url.scheme(), "blob" | "data") {
        Url::parse(page).ok()?
    } else {
        url
    };
    public_destination(&site).then(|| site.origin().ascii_serialization())
}
