//! Copies of files that a person wants to keep with the notes. A link in a note names its copy by a place inside the
//! notebook, so it still opens after the whole folder was moved.
use super::*;

pub(super) const ATTACHMENTS: &str = "attachments";
pub(super) const ATTACHMENT: usize = 64 << 20;

/// The name of a copy, when the reference leads to a plain file in the folder for them.
pub(super) fn own_name(reference: &str) -> Option<&str> {
    let name = reference.strip_prefix("attachments/")?;
    plain_name(name).then_some(name)
}
/// A name that means the same file on every system, and nothing but a file.
pub(super) fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name.len() <= 255
        && (ff_export::sanitise(name) == name || unnumbered(name).is_some_and(|n| plain_name(&n)))
}
/// The name from before a number was added because it was taken. A long one only fits without its number.
fn unnumbered(name: &str) -> Option<String> {
    use ff_export::names::{ext, stem};
    let (first, n) = stem(name).strip_suffix(')')?.rsplit_once(" (")?;
    let numbered = !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    numbered.then(|| match ext(name) {
        "" => first.to_owned(),
        ext => format!("{first}.{ext}"),
    })
}
/// A plain name for new files. A name that was cut after a space is only plain after the second time.
pub(super) fn made_plain(name: &str) -> String {
    ff_export::sanitise(&ff_export::sanitise(name))
}

/// How many links should lead to a copy but hold no usable name of one.
pub(super) fn unusable(links: &[String]) -> usize {
    let lost = |raw: &&String| {
        let place = serde_json::from_str::<serde_json::Value>(raw).ok();
        let copy = place.as_ref().and_then(|p| p.get("copy")?.as_str());
        copy.is_some_and(|c| own_name(c).is_none())
    };
    links.iter().filter(|l| l.contains("\"copy\"")).filter(lost).count()
}
/// The copies that the links of a note lead to.
pub(super) fn named(links: &[String]) -> Vec<String> {
    let copy = |raw: &String| {
        let place: serde_json::Value = serde_json::from_str(raw).ok()?;
        let copy = place.get("copy")?.as_str()?;
        own_name(copy).map(|_| copy.to_owned())
    };
    links
        .iter()
        .filter(|l| l.contains("\"copy\""))
        .filter_map(copy)
        .collect()
}
/// Leads links to copies that got another name.
pub(super) fn point(links: &mut [String], names: &HashMap<String, String>) -> bool {
    let mut any = false;
    for raw in links.iter_mut().filter(|l| l.contains("\"copy\"")) {
        let Ok(mut place) = serde_json::from_str::<serde_json::Value>(raw) else {
            continue;
        };
        let to = place.get("copy").and_then(|c| c.as_str()).and_then(|c| names.get(c));
        if let Some(to) = to.cloned() {
            place["copy"] = to.into();
            *raw = place.to_string();
            any = true;
        }
    }
    any
}

pub(super) fn keep(folder: &Path, name: &str, bytes: &[u8]) -> Result<String> {
    if bytes.len() > ATTACHMENT {
        return Err(too_large());
    }
    let name = made_plain(name.trim_start_matches(['.', ' ']));
    let dir = subfolder(folder, ATTACHMENTS)?;
    let path = write_file(&dir, &name, bytes, None)?;
    let name = path.file_name().and_then(|s| s.to_str()).ok_or(FfError::InputChanged)?;
    Ok(format!("{ATTACHMENTS}/{name}"))
}
fn too_large() -> FfError {
    FfError::invalid("Copy a file of up to 64 MiB into the notebook. Link a larger one.")
}

/// Where a copy is, while it is a plain file in the folder for them.
fn find(folder: &Path, reference: &str) -> Result<PathBuf> {
    let name = own_name(reference).ok_or_else(|| FfError::invalid("This file is not in the notebook."))?;
    let gone = || FfError::invalid("The copy is no longer in the attachments folder of this notebook.");
    let dir = folder.join(ATTACHMENTS);
    let path = dir.join(name);
    if path.symlink_metadata().is_err() {
        return Err(gone());
    }
    check_folder(&dir)?;
    open_regular(&path)?;
    Ok(path)
}

impl Broker {
    pub(super) fn keep_attachment(&self, book: &Book, handle: &str) -> Result<Reply> {
        let file = self.file(handle)?;
        file.identity.check(&file.path)?;
        if file.identity.len > ATTACHMENT as u64 {
            return Err(too_large());
        }
        let mut bytes = Vec::new();
        File::open(&file.path)?
            .take(ATTACHMENT as u64 + 1)
            .read_to_end(&mut bytes)?;
        file.identity.check(&file.path)?;
        to_json(keep(&book.folder, &file.name, &bytes)?)
    }

    pub(super) fn open_attachment(&self, book: &Book, reference: &str) -> Result<Reply> {
        let path = find(&book.folder, reference)?;
        to_json(self.add(vec![path]).pop().ok_or(FfError::InputChanged)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_name_in_the_folder_leads_to_a_copy() {
        assert_eq!(own_name("attachments/Plan (2).xlsx"), Some("Plan (2).xlsx"));
        for bad in [
            "attachments/",
            "attachments/.hidden",
            "attachments/../Plan.md",
            "attachments/a/b.txt",
            "attachments/a\\b.txt",
            "attachments/con.txt",
            "assets/a.png",
            "/etc/passwd",
        ] {
            assert_eq!(own_name(bad), None, "{bad}");
        }
        let link = r#"{"version":1,"copy":"attachments/a.txt"}"#.to_owned();
        let mut links = vec!["sheet".into(), link, r#"{"copy":"attachments/../b"}"#.into()];
        assert_eq!(named(&links), ["attachments/a.txt"]);
        assert_eq!(unusable(&links), 1);
        let names = HashMap::from([("attachments/a.txt".into(), "attachments/a (2).txt".into())]);
        assert!(point(&mut links, &names) && !point(&mut links, &names));
        assert_eq!(named(&links), ["attachments/a (2).txt"]);
    }

    #[test]
    fn a_long_name_still_leads_to_its_copy_after_it_got_a_number() {
        let dir = tempfile::tempdir().unwrap();
        let folder = fs::canonicalize(dir.path()).unwrap();
        // The second one is cut right after a space.
        for name in [
            format!("{}.txt", "é".repeat(130)),
            format!("{} {}.txt", "a".repeat(199), "b".repeat(9)),
        ] {
            for bytes in [b"one", b"two"] {
                let copy = keep(&folder, &name, bytes).unwrap();
                assert_eq!(fs::read(find(&folder, &copy).unwrap()).unwrap(), bytes);
            }
        }
        let long = "é".repeat(130);
        for bad in [format!("{long}.txt"), format!("{long} (2).txt"), "con (2).txt.".into()] {
            assert!(!plain_name(&bad), "{bad}");
        }
    }

    #[test]
    fn a_second_copy_of_a_name_gets_a_number_and_a_link_is_never_followed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = fs::canonicalize(dir.path()).unwrap();
        assert_eq!(keep(&folder, "Plan.txt", b"one").unwrap(), "attachments/Plan.txt");
        let second = keep(&folder, "Plan.txt", b"two").unwrap();
        assert_eq!(second, "attachments/Plan (2).txt");
        assert_eq!(fs::read(find(&folder, &second).unwrap()).unwrap(), b"two");
        assert_eq!(fs::read(folder.join("attachments/Plan.txt")).unwrap(), b"one");
        assert!(find(&folder, "attachments/Gone.txt").is_err());
        #[cfg(unix)]
        {
            fs::write(folder.join("Secret.md"), "secret").unwrap();
            std::os::unix::fs::symlink(folder.join("Secret.md"), folder.join("attachments/link.txt")).unwrap();
            assert!(find(&folder, "attachments/link.txt").is_err());
        }
    }
}
