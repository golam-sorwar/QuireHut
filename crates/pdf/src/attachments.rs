//! Files attached to a document: carrying them over when documents are joined, and noticing when one would be lost.
//!
//! They stand in the list of the whole document, among the files linked to it, as electronic invoices do, or
//! pinned to a page. Their content is never unpacked here, so a small file can't grow into a large one.
use crate::doc::{read_text, text, Doc};
use ff_core::{FfError, Result, Warning};
use lopdf::{Dictionary, Object, ObjectId};
use std::collections::{BTreeMap, HashMap, HashSet};

/// More than the largest collections other programs make.
pub const MOST: usize = 10_000;
/// Parts of the list that are read. A sound list has fewer parts than files, however deep it goes.
const PARTS: usize = 2 * MOST;
/// Letters in a name. Longer ones can't be saved in a folder on most systems.
const LETTERS: usize = 255;
/// Where a description keeps the name of a file and its content, the newest way first.
const KEYS: [&str; 5] = ["UF", "F", "Unix", "Mac", "DOS"];

/// The packed content of each file with the name people see.
pub type Held = BTreeMap<ObjectId, String>;

/// The content a file description leads to, when it is there.
fn packed(doc: &Doc, spec: &Dictionary) -> Option<ObjectId> {
    let ef = doc.sub(spec, "EF")?;
    KEYS.iter().find_map(|k| {
        let id = ef.get(k.as_bytes()).ok()?.as_reference().ok()?;
        matches!(doc.d.get_object(id), Ok(Object::Stream(_))).then_some(id)
    })
}
fn title(doc: &Doc, spec: &Dictionary) -> Option<String> {
    KEYS.iter()
        .find_map(|k| doc.key(spec, k).and_then(read_text).filter(|t| !t.is_empty()))
}
fn dict_of(o: &Object) -> Option<&Dictionary> {
    match o {
        Object::Dictionary(d) => Some(d),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    }
}
/// Every dictionary in the file with a list of packed contents, also those inside other objects.
fn described(doc: &Doc) -> Vec<&Dictionary> {
    let mut todo: Vec<&Object> = doc.d.objects.values().collect();
    let mut out = vec![];
    while let Some(o) = todo.pop() {
        if let Object::Array(a) = o {
            todo.extend(a);
        } else if let Some(d) = dict_of(o) {
            if doc.sub(d, "EF").is_some() {
                out.push(d);
            }
            todo.extend(d.iter().map(|e| e.1));
        }
    }
    out
}

fn reach(doc: &Doc, from: Vec<&Object>, pages: &[ObjectId]) -> Held {
    let mut found = Held::new();
    let mut seen: HashSet<ObjectId> = pages.iter().copied().collect();
    let mut todo = from;
    todo.extend(pages.iter().filter_map(|p| doc.d.objects.get(p)));
    while let Some(o) = todo.pop() {
        if let Object::Reference(r) = o {
            // Links and comments point back at pages, which count only where they are asked for.
            let page = |o: &Object| o.as_dict().is_ok_and(|d| d.has_type(b"Page") || d.has_type(b"Pages"));
            if seen.insert(*r) {
                todo.extend(doc.d.objects.get(r).filter(|o| !page(o)));
            }
        } else if let Object::Array(a) = o {
            todo.extend(a);
        } else if let Some(d) = dict_of(o) {
            if let Some(id) = d.has(b"EF").then(|| packed(doc, d)).flatten() {
                found
                    .entry(id)
                    .or_insert_with(|| title(doc, d).unwrap_or_else(|| "attachment".into()));
            }
            todo.extend(d.iter().filter(|e| e.0 != b"Parent").map(|e| e.1));
        }
    }
    found
}
/// Every file a person can still reach in this document.
pub fn held(doc: &Doc) -> Held {
    let Some(c) = doc.catalog().ok().filter(|_| !described(doc).is_empty()) else {
        return Held::new();
    };
    reach(doc, c.iter().map(|e| e.1).collect(), &doc.page_ids())
}
/// Every file, and whether it moves into another document together with these pages.
pub fn carried(doc: &Doc, pages: &[ObjectId]) -> BTreeMap<ObjectId, (String, bool)> {
    let all = held(doc);
    if all.is_empty() {
        return BTreeMap::new();
    }
    let mut from = vec![];
    if let Ok(c) = doc.catalog() {
        from.extend(doc.sub(c, "Names").and_then(|n| n.get(b"EmbeddedFiles").ok()));
        from.extend(c.get(b"AF").ok());
    }
    let kept = reach(doc, from, pages);
    all.into_iter()
        .map(|(id, n)| (id, (n, kept.contains_key(&id))))
        .collect()
}

/// A name for a message, without signs that could turn or break the line.
fn shown(name: &str) -> String {
    let odd = |c: &char| {
        c.is_control() || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let mut s: String = name.chars().filter(|c| !odd(c)).take(81).collect();
    if s.chars().count() > 80 {
        s = s.chars().take(79).chain(['…']).collect();
    }
    s
}
/// Adds names to a warning, which may already stand there because of an earlier file.
fn tell(doc: &mut Doc, code: &str, names: impl IntoIterator<Item = String>) {
    let mut names = names.into_iter().peekable();
    if names.peek().is_none() {
        return;
    }
    doc.warn(code, "");
    let Some(w) = doc.warnings.iter_mut().find(|w| w.code == code) else {
        return;
    };
    for n in names {
        if w.detail.ends_with(", …") {
            return;
        }
        if !w.detail.is_empty() {
            w.detail += ", ";
        }
        w.detail += &if w.detail.len() > 1000 { "…".into() } else { shown(&n) };
    }
}
/// Hands a warning on to the document that takes over the files. One about files adds its names.
pub(crate) fn pass_on(doc: &mut Doc, w: Warning) {
    if w.code.starts_with("attachments-") {
        tell(doc, &w.code, w.detail.split(", ").map(String::from));
    } else {
        doc.warn(&w.code, w.detail);
    }
}
/// Says which files are not in the result.
pub fn left_out(doc: &mut Doc, names: impl IntoIterator<Item = String>) {
    tell(doc, "attachments-left-out", names);
}
/// Says which of the files held before are gone now. A document that was built anew has other object numbers, so
/// there only the names can be compared.
pub fn missed(doc: &mut Doc, before: Held, anew: bool) {
    if before.is_empty() {
        return;
    }
    let now = held(doc);
    let names: HashSet<&String> = now.values().collect();
    let gone: Vec<String> = before
        .into_iter()
        .filter(|(id, n)| {
            if anew {
                !names.contains(n)
            } else {
                !now.contains_key(id)
            }
        })
        .map(|b| b.1)
        .collect();
    left_out(doc, gone);
}
/// Says that every part of a divided document holds the same files.
pub(crate) fn in_every_part(doc: &mut Doc, names: impl IntoIterator<Item = String>) {
    tell(doc, "attachments-in-every-part", names);
}

fn many() -> FfError {
    FfError::invalid(
        "a document holds more than 10,000 attached files, which is too many to carry over; remove them with Clean before sharing first",
    )
}
/// The files of a whole document: its list with the key of each entry, and those linked to it.
#[derive(Default)]
pub(crate) struct Files {
    listed: Vec<(Vec<u8>, Object)>,
    linked: Vec<Object>,
}
pub(crate) fn files(doc: &Doc) -> Result<Files> {
    let mut out = Files::default();
    let c = doc.catalog()?;
    let mut todo: Vec<&Object> = doc
        .sub(c, "Names")
        .and_then(|n| n.get(b"EmbeddedFiles").ok())
        .into_iter()
        .collect();
    let mut seen = HashSet::new();
    let (mut parts, mut entries) = (0, 0);
    while let Some(o) = todo.pop() {
        // A list that leads back to itself is read once.
        if o.as_reference().is_ok_and(|r| !seen.insert(r)) {
            continue;
        }
        parts += 1;
        let Ok(d) = doc.get(o).as_dict() else { continue };
        if let Some(Object::Array(a)) = doc.key(d, "Names") {
            entries += a.len() / 2;
            if entries > MOST {
                return Err(many());
            }
            for p in a.as_chunks::<2>().0 {
                let key = doc.get(&p[0]).as_str().unwrap_or_default().to_vec();
                if doc.get(&p[1]).as_dict().is_ok() {
                    out.listed.push((key, p[1].clone()));
                }
            }
        }
        if let Some(Object::Array(k)) = doc.key(d, "Kids") {
            if parts + todo.len() + k.len() > PARTS {
                return Err(many());
            }
            todo.extend(k.iter().rev());
        }
    }
    let linked = c.get(b"AF").ok();
    match linked.map(|l| doc.get(l)) {
        Some(Object::Array(a)) if a.len() > MOST => return Err(many()),
        Some(Object::Array(a)) => out.linked = a.iter().filter(|o| doc.get(o).as_dict().is_ok()).cloned().collect(),
        Some(Object::Dictionary(_)) => out.linked.extend(linked.cloned()),
        _ => {}
    }
    Ok(out)
}
fn write(doc: &mut Doc, mut f: Files) -> Result<()> {
    if f.listed.len() > MOST || f.linked.len() > MOST {
        return Err(many());
    }
    let root = doc.root_id()?;
    let mut names = doc.sub(doc.catalog()?, "Names").cloned().unwrap_or_default();
    names.remove(b"EmbeddedFiles");
    if !f.listed.is_empty() {
        f.listed.sort_by(|a, b| a.0.cmp(&b.0));
        let list = f
            .listed
            .into_iter()
            .flat_map(|(k, o)| [Object::String(k, lopdf::StringFormat::Literal), o])
            .collect();
        let list = doc
            .d
            .add_object(Dictionary::from_iter([("Names", Object::Array(list))]));
        names.set("EmbeddedFiles", list);
    }
    let c = doc.dict_mut(root)?;
    if names.is_empty() {
        c.remove(b"Names");
    } else {
        c.set("Names", names);
    }
    if f.linked.is_empty() {
        c.remove(b"AF");
    } else {
        c.set("AF", Object::Array(f.linked));
    }
    Ok(())
}
/// Adds the files of another document, whose objects are here already.
pub(crate) fn add(doc: &mut Doc, new: Files) -> Result<()> {
    if new.listed.is_empty() && new.linked.is_empty() {
        return Ok(());
    }
    let mut all = files(doc)?;
    all.listed.extend(new.listed);
    all.linked.extend(new.linked);
    write(doc, all)
}
/// Takes away the list and the links of the whole document. Files pinned to pages stay.
pub fn unlist(doc: &mut Doc) -> Result<()> {
    write(doc, Files::default())
}

/// Names and keys that are in use.
#[derive(Default)]
struct Taken {
    names: HashSet<String>,
    keys: HashSet<Vec<u8>>,
    next: HashMap<String, usize>,
    spare: usize,
}
impl Taken {
    fn of(doc: &Doc, f: &Files) -> Self {
        let mut t = Self::default();
        t.keys.extend(f.listed.iter().map(|l| l.0.clone()));
        let all = f.listed.iter().map(|l| &l.1).chain(&f.linked);
        t.names
            .extend(all.filter_map(|o| title(doc, doc.get(o).as_dict().ok()?)));
        t
    }
    /// The name itself, or with a number like any other result: `list (2).csv`.
    fn name(&mut self, wanted: &str) -> String {
        let (stem, ext) = match wanted.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() && e.chars().count() <= 16 => (s, format!(".{e}")),
            _ => (wanted, String::new()),
        };
        let long = wanted.chars().count() > LETTERS;
        let stem: String = if long {
            stem.chars().take(LETTERS - 30).collect()
        } else {
            stem.into()
        };
        let mut n = self.next.get(wanted).copied().unwrap_or(1);
        loop {
            let s = if n == 1 {
                format!("{stem}{ext}")
            } else {
                format!("{stem} ({n}){ext}")
            };
            n += 1;
            if self.names.insert(s.clone()) {
                self.next.insert(wanted.into(), n);
                return s;
            }
        }
    }
    fn key(&mut self, own: &[u8], name: &str) -> Vec<u8> {
        let bytes = |s: &str| text(s).as_str().unwrap_or_default().to_vec();
        for k in [own.to_vec(), bytes(name)] {
            if !k.is_empty() && k.len() <= 4 * LETTERS && self.keys.insert(k.clone()) {
                return k;
            }
        }
        loop {
            // The number only goes up, so many equal keys don't take long.
            self.spare += 1;
            let k = bytes(&format!("{name} {}", self.spare));
            if self.keys.insert(k.clone()) {
                return k;
            }
        }
    }
}

/// Gives files names that are free, each with an object of its own.
struct Naming {
    taken: Taken,
    /// One file can be described in several places and keeps one name in all of them.
    given: HashMap<(ObjectId, String), (String, ObjectId)>,
    renamed: Vec<String>,
    empty: Vec<String>,
}
impl Naming {
    fn new(taken: Taken) -> Self {
        Self {
            taken,
            given: HashMap::new(),
            renamed: vec![],
            empty: vec![],
        }
    }
    /// The object and name of one file, or nothing when its content is missing.
    fn place(&mut self, doc: &mut Doc, key: &[u8], o: &Object) -> Result<Option<(ObjectId, String)>> {
        let Ok(mut spec) = doc.get(o).as_dict().cloned() else {
            return Ok(None);
        };
        let own = title(doc, &spec);
        let wanted = own
            .clone()
            .or_else(|| read_text(&Object::String(key.to_vec(), lopdf::StringFormat::Literal)))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "attachment".into());
        let Some(content) = packed(doc, &spec) else {
            if !self.empty.contains(&wanted) {
                self.empty.push(wanted);
            }
            return Ok(None);
        };
        let known = self.given.get(&(content, wanted.clone())).cloned();
        let name = match &known {
            Some(k) => k.0.clone(),
            None => self.taken.name(&wanted),
        };
        let id = match (o, &known) {
            (Object::Reference(r), _) => *r,
            (_, Some(k)) => return Ok(Some((k.1, name))),
            _ => doc.d.add_object(spec.clone()),
        };
        if name != wanted {
            if known.is_none() {
                self.renamed.push(name.clone());
            }
            spec.set("F", text(&name));
            spec.set("UF", text(&name));
            *doc.dict_mut(id)? = spec;
            // A file described once and named in two lists is met again under its new name.
            self.given.insert((content, name.clone()), (name.clone(), id));
        }
        self.given.insert((content, wanted), (name.clone(), id));
        Ok(Some((id, name)))
    }
    fn tell(self, doc: &mut Doc) {
        tell(doc, "attachments-renamed", self.renamed);
        left_out(doc, self.empty);
    }
}

/// Renames files with a name the other document uses already, before the two are combined.
pub(crate) fn prepare_merge(into: &Doc, other: &mut Doc) -> Result<()> {
    let theirs = files(other)?;
    if theirs.listed.is_empty() && theirs.linked.is_empty() {
        return unlist(other);
    }
    let mut n = Naming::new(Taken::of(into, &files(into)?));
    let mut new = Files::default();
    let (mut moved, mut met) = (HashMap::new(), HashSet::new());
    for (key, o) in theirs.listed {
        if let Some((id, name)) = n.place(other, &key, &o)? {
            let k = n.taken.key(&key, &name);
            // A link means the first file with its key.
            if met.insert(key.clone()) && k != key {
                moved.insert(key, k.clone());
            }
            new.listed.push((k, id.into()));
        }
    }
    let mut seen = HashSet::new();
    for o in theirs.linked {
        if let Some((id, _)) = n.place(other, b"", &o)? {
            if seen.insert(id) {
                new.linked.push(id.into());
            }
        }
    }
    follow(other, &moved);
    n.tell(other);
    write(other, new)
}
/// Links that open an attached document name it by its key.
fn follow(doc: &mut Doc, moved: &HashMap<Vec<u8>, Vec<u8>>) {
    if moved.is_empty() {
        return;
    }
    let mut todo: Vec<&mut Object> = doc.d.objects.values_mut().collect();
    while let Some(o) = todo.pop() {
        match o {
            Object::Array(a) => todo.extend(a),
            Object::Dictionary(d) => {
                let link = d.get(b"S").is_ok_and(|s| s.as_name().is_ok_and(|n| n == b"GoToE"));
                let target = d.get_mut(b"T").ok().filter(|_| link);
                if let Some(Object::String(n, _)) = target
                    .and_then(|t| t.as_dict_mut().ok())
                    .and_then(|t| t.get_mut(b"N").ok())
                {
                    if let Some(k) = moved.get(n) {
                        *n = k.clone();
                    }
                }
                todo.extend(d.iter_mut().map(|e| e.1));
            }
            _ => {}
        }
    }
}

/// Puts files into the list of the whole document, unless it holds them already. Returns their names.
fn list(doc: &mut Doc, specs: Vec<Object>) -> Result<Vec<String>> {
    if specs.is_empty() {
        return Ok(vec![]);
    }
    let all = files(doc)?;
    let content = |doc: &Doc, o: &Object| packed(doc, doc.get(o).as_dict().ok()?);
    let mut have: HashSet<ObjectId> = all
        .listed
        .iter()
        .map(|l| &l.1)
        .chain(&all.linked)
        .filter_map(|o| content(doc, o))
        .collect();
    let mut n = Naming::new(Taken::of(doc, &all));
    let mut new = Files::default();
    let mut names = vec![];
    for o in specs {
        if !content(doc, &o).is_some_and(|c| have.insert(c)) {
            continue;
        }
        if let Some((id, name)) = n.place(doc, b"", &o)? {
            new.listed.push((n.taken.key(b"", &name), id.into()));
            names.push(name);
        }
    }
    n.tell(doc);
    add(doc, new)?;
    Ok(names)
}
/// Files whose pins are about to go stay in the list of the whole document.
pub(crate) fn keep(doc: &mut Doc, specs: Vec<Object>) -> Result<()> {
    let names = list(doc, specs)?;
    tell(doc, "attachments-moved", names);
    Ok(())
}
/// The file a pin on a page holds.
pub(crate) fn pinned(d: &Dictionary) -> Option<Object> {
    let pin = d
        .get(b"Subtype")
        .is_ok_and(|s| s.as_name().is_ok_and(|n| n == b"FileAttachment"));
    pin.then(|| d.get(b"FS").ok().cloned()).flatten()
}
/// Keeps every pinned file, for a result in which the pins have no place. With `linked`, also those that are only
/// linked to a page, because the page itself goes.
pub(crate) fn unpin(doc: &mut Doc, linked: bool) -> Result<()> {
    let mut specs = vec![];
    for p in doc.page_ids() {
        let page = doc.dict(p)?;
        let list = |k: &str| doc.key(page, k).and_then(|a| a.as_array().ok()).into_iter().flatten();
        specs.extend(list("Annots").filter_map(|a| pinned(doc.get(a).as_dict().ok()?)));
        if linked {
            specs.extend(list("AF").cloned());
        }
    }
    keep(doc, specs)
}
/// A document without pages that holds the files of this one, for a result that is built anew.
pub(crate) fn alone(mut doc: Doc) -> Result<Option<Doc>> {
    if held(&doc).is_empty() {
        return Ok(None);
    }
    doc.warnings.clear();
    unpin(&mut doc, true)?;
    let all = files(&doc)?;
    let root = doc.root_id()?;
    let pages = doc.catalog()?.get(b"Pages").cloned();
    let c = doc.dict_mut(root)?;
    *c = Dictionary::from_iter([("Type", crate::doc::name("Catalog"))]);
    if let Ok(p) = pages {
        c.set("Pages", p);
    }
    doc.set_pages(&[])?;
    write(&mut doc, all)?;
    doc.d.trailer = Dictionary::from_iter([("Root", Object::Reference(root))]);
    doc.d.prune_objects();
    Ok(Some(doc))
}

/// Empties every description of an attached file, wherever it stands, and the list of the document.
pub fn remove(doc: &mut Doc) -> Result<()> {
    unlist(doc)?;
    // Fonts and pictures can have any name inside a page, so only what looks like a list of contents counts.
    let contents = |d: &Dictionary| !d.is_empty() && d.iter().all(|e| KEYS.iter().any(|k| k.as_bytes() == e.0));
    let apart: HashSet<ObjectId> = (doc.d.objects.iter())
        .filter(|(_, o)| o.as_dict().is_ok_and(contents))
        .map(|(id, _)| *id)
        .collect();
    let mut todo: Vec<&mut Object> = doc.d.objects.values_mut().collect();
    while let Some(o) = todo.pop() {
        match o {
            Object::Array(a) => todo.extend(a),
            Object::Stream(s) => todo.extend(s.dict.iter_mut().map(|e| e.1)),
            Object::Dictionary(d) => {
                let named = d.has(b"UF") || d.has(b"F") || d.has_type(b"Filespec");
                let file = d.get(b"EF").is_ok_and(|e| match e {
                    Object::Dictionary(e) => contents(e),
                    Object::Reference(r) => apart.contains(r),
                    _ => false,
                });
                if named && file {
                    *d = Dictionary::new();
                }
                todo.extend(d.iter_mut().map(|e| e.1));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Puts files into the list that are still in a damaged document, but that nothing leads to any more.
pub(crate) fn gather(doc: &mut Doc) -> Result<()> {
    let there = held(doc);
    let (mut specs, mut lost) = (vec![], vec![]);
    for d in described(doc) {
        match packed(doc, d) {
            Some(id) if there.contains_key(&id) => {}
            Some(_) if specs.len() < MOST => specs.push(Object::Dictionary(d.clone())),
            _ => lost.extend(title(doc, d)),
        }
    }
    list(doc, specs)?;
    left_out(doc, lost);
    Ok(())
}

/// Some documents lock only their attached files, or lock those in another way than the pages. The reader leaves
/// such files locked, and a result is saved without the key, so nobody could open them any more.
pub(crate) fn unlock(doc: &mut Doc, source: &[u8]) {
    let Some(state) = doc.d.encryption_state.clone() else {
        return;
    };
    // The usual way for everything was applied already.
    let usual = state.default_stream_filter();
    let open = usual.is_empty() || usual == b"Identity";
    let way = source.windows(4).position(|w| w == b"/EFF").map(|at| {
        let rest = source[at + 4..].trim_ascii_start();
        let rest = rest.strip_prefix(b"/").unwrap_or_default();
        let end = rest
            .iter()
            .position(|b| !b.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        rest[..end].to_vec()
    });
    let ids: HashSet<ObjectId> = described(doc).into_iter().filter_map(|d| packed(doc, d)).collect();
    for id in ids {
        let Ok(Object::Stream(s)) = doc.d.get_object_mut(id) else {
            continue;
        };
        let filters: Vec<Vec<u8>> = s
            .filters()
            .map(|f| f.into_iter().map(<[u8]>::to_vec).collect())
            .unwrap_or_default();
        let own = filters.iter().position(|f| f == b"Crypt");
        let named = match (own, s.dict.get(b"DecodeParms")) {
            (Some(i), Ok(Object::Array(a))) => a
                .get(i)
                .and_then(|p| p.as_dict().ok()?.get(b"Name").ok()?.as_name().ok())
                .map(<[u8]>::to_vec),
            (Some(_), _) => None,
            (None, _) => way.clone(),
        };
        let filter = named.filter(|_| open).and_then(|n| state.crypt_filters().get(&n));
        if let Some(f) = filter {
            let key = f.compute_key(state.file_encryption_key(), id);
            if let Ok(plain) = key.and_then(|k| f.decrypt(&k, &s.content)) {
                s.set_content(plain);
            }
        }
        if let Some(i) = own {
            let rest: Vec<Object> = (filters.into_iter().enumerate())
                .filter(|f| f.0 != i)
                .map(|f| Object::Name(f.1))
                .collect();
            if let Ok(Object::Array(a)) = s.dict.get_mut(b"DecodeParms") {
                if i < a.len() {
                    a.remove(i);
                }
            }
            if rest.is_empty() || !matches!(s.dict.get(b"DecodeParms"), Ok(Object::Array(_))) {
                s.dict.remove(b"DecodeParms");
            }
            if rest.is_empty() {
                s.dict.remove(b"Filter");
            } else {
                s.dict.set("Filter", Object::Array(rest));
            }
        }
    }
}
