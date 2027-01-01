//! Files attached to a document: carrying them over when documents are joined, and noticing when one would be lost.
//!
//! They stand in the list of the whole document, among the files linked to it, as electronic invoices do, or
//! pinned to a page. Their content is never unpacked here, so a small file can't grow into a large one.
use crate::doc::{read_text, text, Doc};
use ff_core::{FfError, Result, Warning};
use lopdf::{xref::XrefEntry, Dictionary, Object, ObjectId, Stream};
use std::collections::{BTreeMap, HashMap, HashSet};

/// More than the largest collections other programs make.
pub const MOST: usize = 10_000;
/// Parts of the list that are read. A sound list has fewer parts than files, however deep it goes.
const PARTS: usize = 2 * MOST;
/// Letters in a name. Longer ones can't be saved in a folder on most systems.
const LETTERS: usize = 255;
/// Bytes of a name or key that are looked at. Thousands of files can share one name of many megabytes.
const RAW: usize = 4096;
/// Where a description keeps the name of a file and its content, the newest way first.
const KEYS: [&str; 5] = ["UF", "F", "Unix", "Mac", "DOS"];

/// The packed content of each file with the name people see.
pub type Held = BTreeMap<ObjectId, String>;

/// What was found behind the lists of contents. Many descriptions can share one list, which is read once.
#[derive(Default)]
struct Look {
    first: HashMap<(ObjectId, u8), Option<ObjectId>>,
    known: HashMap<ObjectId, Option<ObjectId>>,
}
impl Look {
    /// The first packed content behind an entry. Related files stand in an array of names and contents.
    fn first(&mut self, doc: &Doc, o: &Object, level: u8) -> Option<ObjectId> {
        let r = o.as_reference().ok();
        if let Some(r) = r {
            if let Some(known) = self.first.get(&(r, level)) {
                return *known;
            }
            self.first.insert((r, level), None);
        }
        let (id, target) = doc.d.dereference(o).ok()?;
        let found = match target {
            Object::Stream(_) => id,
            Object::Dictionary(d) if level == 0 => d.iter().find_map(|e| self.first(doc, e.1, 1)),
            Object::Array(a) if level < 3 => a.iter().find_map(|o| self.first(doc, o, level + 1)),
            _ => None,
        };
        if let Some(r) = r {
            self.first.insert((r, level), found);
        }
        found
    }
    /// The content a file description leads to, when it is there. This one rule says what an attached file is, for
    /// keeping it as well as for removing it. Fonts and pictures can have any name inside a page, also `EF`, but
    /// what stands behind that name has no contents under the keys of a description.
    fn packed(&mut self, doc: &Doc, spec: &Dictionary) -> Option<ObjectId> {
        for part in PARTS_OF {
            let Ok(list) = spec.get(part) else { continue };
            let shared = list.as_reference().ok();
            let known = shared.and_then(|r| self.known.get(&r).copied()).unwrap_or_else(|| {
                dict_of(doc.get(list)).and_then(|l| {
                    let mut of = KEYS.iter().filter_map(|k| l.get(k.as_bytes()).ok());
                    of.find_map(|o| self.first(doc, o, 1))
                })
            });
            if let Some(r) = shared {
                self.known.insert(r, known);
            }
            let found = known.or_else(|| named(doc, spec).then(|| self.first(doc, list, 0)).flatten());
            if found.is_some() {
                return found;
            }
        }
        None
    }
    fn describes(&mut self, doc: &Doc, d: &Dictionary) -> bool {
        PARTS_OF.iter().any(|k| d.has(k)) && (is_spec(d) || self.packed(doc, d).is_some())
    }
}
/// Where a description keeps its content and the files that belong to it.
const PARTS_OF: [&[u8]; 2] = [b"EF", b"RF"];

fn is_spec(d: &Dictionary) -> bool {
    d.has_type(b"Filespec") || d.has_type(b"F")
}
fn named(doc: &Doc, d: &Dictionary) -> bool {
    is_spec(d) || KEYS.iter().any(|k| matches!(doc.key(d, k), Some(Object::String(..))))
}
/// Every packed content behind a description, not only the first.
fn contents(doc: &Doc, spec: &Dictionary, seen: &mut HashSet<(ObjectId, u8)>) -> Vec<ObjectId> {
    let all = named(doc, spec);
    let mut out = vec![];
    let mut todo: Vec<(&Object, u8)> = vec![];
    for list in PARTS_OF.iter().filter_map(|p| spec.get(p).ok()) {
        if all {
            todo.push((list, 0));
        } else if list.as_reference().is_ok_and(|r| !seen.insert((r, u8::MAX))) {
            // Read before, for another description with the same list.
        } else if let Some(l) = dict_of(doc.get(list)) {
            todo.extend(KEYS.iter().filter_map(|k| Some((l.get(k.as_bytes()).ok()?, 1))));
        }
    }
    while let Some((o, level)) = todo.pop() {
        if o.as_reference().is_ok_and(|r| !seen.insert((r, level))) {
            continue;
        }
        match doc.d.dereference(o) {
            Ok((Some(id), Object::Stream(s))) => {
                out.push(id);
                if level == 0 {
                    todo.extend(KEYS.iter().filter_map(|k| Some((s.dict.get(k.as_bytes()).ok()?, 1))));
                }
            }
            Ok((_, Object::Dictionary(d))) if level == 0 => todo.extend(d.iter().map(|e| (e.1, 1))),
            Ok((_, Object::Array(a))) if level < 3 => todo.extend(a.iter().map(|o| (o, level + 1))),
            _ => {}
        }
    }
    out
}

/// A name as people see it, never longer than a few hundred letters. Its start and its ending are kept.
fn brief(o: &Object) -> Option<String> {
    let s = match o {
        Object::String(b, k) if b.len() > RAW => read_text(&Object::String(b[..RAW].to_vec(), *k)),
        Object::Name(b) if b.len() > RAW => read_text(&Object::Name(b[..RAW].to_vec())),
        o => read_text(o),
    }?;
    let n = s.chars().count();
    Some(if n > LETTERS + 45 {
        s.chars().take(LETTERS + 25).chain(s.chars().skip(n - 20)).collect()
    } else {
        s
    })
}
/// The name of an attached file.
pub(crate) fn title(doc: &Doc, spec: &Dictionary) -> Option<String> {
    KEYS.iter()
        .find_map(|k| doc.key(spec, k).and_then(brief).filter(|t| !t.is_empty()))
}
fn title_or(doc: &Doc, spec: &Dictionary) -> String {
    title(doc, spec).unwrap_or_else(|| "attachment".into())
}
fn dict_of(o: &Object) -> Option<&Dictionary> {
    match o {
        Object::Dictionary(d) => Some(d),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    }
}
/// The descriptions of attached files in one object, also those inside other values.
fn within<'a>(doc: &Doc, o: &'a Object, look: &mut Look, out: &mut Vec<&'a Dictionary>) {
    let mut todo = vec![o];
    while let Some(o) = todo.pop() {
        if let Object::Array(a) = o {
            todo.extend(a);
        } else if let Some(d) = dict_of(o) {
            if look.describes(doc, d) {
                out.push(d);
            }
            todo.extend(d.iter().map(|e| e.1));
        }
    }
}
/// Every description in the file, whether anything leads to it or not.
fn described(doc: &Doc) -> Vec<&Dictionary> {
    let (mut look, mut out) = (Look::default(), vec![]);
    for o in doc.d.objects.values() {
        within(doc, o, &mut look, &mut out);
    }
    out
}
/// Contents that say themselves that they are an attached file.
fn marked(s: &Stream) -> bool {
    s.dict.has_type(b"EmbeddedFile") && !s.content.is_empty()
}
/// The names of all attached files, also of those that no list leads to.
pub(crate) fn names(doc: &Doc) -> Vec<String> {
    let all: Vec<String> = described(doc).into_iter().map(|d| title_or(doc, d)).collect();
    let loose = |o: &Object| o.as_stream().is_ok_and(marked);
    if all.is_empty() && doc.d.objects.values().any(loose) {
        return vec!["attachment".into()];
    }
    all
}

fn reach(doc: &Doc, from: Vec<&Object>, pages: &[ObjectId]) -> Held {
    let mut found = Held::new();
    let mut look = Look::default();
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
            if let Some(id) = look.packed(doc, d) {
                found.entry(id).or_insert_with(|| title_or(doc, d));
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
    let more = doc.d.trailer.iter().filter(|e| e.0 != b"Root").map(|e| e.1);
    reach(doc, c.iter().map(|e| e.1).chain(more).collect(), &doc.page_ids())
}
/// Where the files of the whole document start.
fn roots(doc: &Doc) -> Vec<&Object> {
    let Ok(c) = doc.catalog() else { return vec![] };
    let list = doc.sub(c, "Names").and_then(|n| n.get(b"EmbeddedFiles").ok());
    list.into_iter().chain(c.get(b"AF").ok()).collect()
}
/// Every file, and whether it moves into another document together with these pages.
pub fn carried(doc: &Doc, pages: &[ObjectId]) -> BTreeMap<ObjectId, (String, bool)> {
    let all = held(doc);
    if all.is_empty() {
        return BTreeMap::new();
    }
    let kept = reach(doc, roots(doc), pages);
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
/// Whether a warning says these names already.
fn told(detail: &str, names: &str) -> bool {
    format!(", {detail}, ").contains(&format!(", {names}, "))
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
        let n = shown(&n);
        if told(&w.detail, &n) {
            continue;
        }
        if !w.detail.is_empty() {
            w.detail += ", ";
        }
        w.detail += &if w.detail.len() > 1000 { "…".into() } else { n };
    }
}
/// Hands a warning on to the document that takes over the files. One about files adds its names.
pub(crate) fn pass_on(doc: &mut Doc, w: Warning) {
    if w.code.starts_with("attachments-") {
        match doc.warnings.iter_mut().find(|o| o.code == w.code) {
            Some(o) if o.detail.ends_with(", …") || told(&o.detail, &w.detail) => {}
            Some(o) if o.detail.len() > 1000 => o.detail += ", …",
            Some(o) => o.detail += &format!(", {}", w.detail),
            None => doc.warnings.push(w),
        }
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
    let gone = if anew {
        unmatched(before.into_values(), now.into_values())
    } else {
        let gone = before.into_iter().filter(|(id, _)| !now.contains_key(id));
        gone.map(|b| b.1).collect()
    };
    left_out(doc, gone);
}
/// The names that have no counterpart. A file can have been shortened or numbered on its way.
fn unmatched(before: impl Iterator<Item = String>, now: impl Iterator<Item = String>) -> Vec<String> {
    let mut there: HashMap<String, usize> = HashMap::new();
    now.for_each(|n| *there.entry(n).or_default() += 1);
    let take = |there: &mut HashMap<String, usize>, n: &str| {
        let Some(c) = there.get_mut(n).filter(|c| **c > 0) else {
            return false;
        };
        *c -= 1;
        true
    };
    let short = |n: &str| {
        let (stem, ext) = parts(n);
        stem + &ext
    };
    let rest: Vec<String> = before
        .filter(|n| !take(&mut there, n) && !take(&mut there, &short(n)))
        .collect();
    let mut plain: HashMap<String, usize> = HashMap::new();
    for (n, c) in there {
        let (stem, ext) = parts(&n);
        let numbered = stem.strip_suffix(')').and_then(|s| s.rsplit_once(" ("));
        if let Some((s, _)) = numbered.filter(|s| s.1.parse::<usize>().is_ok()) {
            *plain.entry(format!("{s}{ext}")).or_default() += c;
        }
    }
    rest.into_iter().filter(|n| !take(&mut plain, &short(n))).collect()
}
/// Says that every part of a divided document holds the same files.
pub(crate) fn in_every_part(doc: &mut Doc, names: impl IntoIterator<Item = String>) {
    tell(doc, "attachments-in-every-part", names);
}

/// An entry of the list: its key and the description of the file.
struct Entry {
    key: Vec<u8>,
    /// A key that is too long to look at stays as it is, unless the file moves.
    whole: Option<Object>,
    spec: Object,
}
/// The files of a whole document: its list, and those linked to it.
#[derive(Default)]
pub(crate) struct Files {
    listed: Vec<Entry>,
    linked: Vec<Object>,
    /// There are more than can be carried over, and they were not read to the end.
    over: bool,
}
impl Files {
    fn is_empty(&self) -> bool {
        self.listed.is_empty() && self.linked.is_empty() && !self.over
    }
    fn room(&self, listed: usize, linked: usize) -> bool {
        !self.over && self.listed.len() + listed <= MOST && self.linked.len() + linked <= MOST
    }
}
pub(crate) fn files(doc: &Doc) -> Result<Files> {
    let mut out = Files::default();
    let c = doc.catalog()?;
    let mut todo: Vec<&Object> = doc
        .sub(c, "Names")
        .and_then(|n| n.get(b"EmbeddedFiles").ok())
        .into_iter()
        .collect();
    // A list that leads back to itself, or a part that is used twice, is read once.
    let mut seen = HashSet::new();
    let mut new = |o: &Object| o.as_reference().map_or(true, |r| seen.insert(r));
    let mut parts = 0;
    while let Some(o) = todo.pop() {
        if !new(o) {
            continue;
        }
        parts += 1;
        let Ok(d) = doc.get(o).as_dict() else { continue };
        if let Some(a) = d.get(b"Names").ok().filter(|a| new(a)) {
            for p in doc.get(a).as_array().into_iter().flat_map(|a| a.as_chunks::<2>().0) {
                if out.listed.len() == MOST {
                    out.over = true;
                    return Ok(out);
                }
                let key = doc.get(&p[0]).as_str().unwrap_or_default();
                out.listed.push(Entry {
                    key: key[..key.len().min(RAW)].to_vec(),
                    whole: (key.len() > RAW).then(|| p[0].clone()),
                    spec: p[1].clone(),
                });
            }
        }
        if let Some(k) = d.get(b"Kids").ok().filter(|k| new(k)) {
            let Ok(k) = doc.get(k).as_array() else { continue };
            if parts + todo.len() + k.len() > PARTS {
                out.over = true;
                return Ok(out);
            }
            todo.extend(k.iter().rev());
        }
    }
    let linked = c.get(b"AF").ok();
    match linked.map(|l| doc.get(l)) {
        Some(Object::Array(a)) if a.len() > MOST => out.over = true,
        Some(Object::Array(a)) => out.linked = a.iter().filter(|o| dict_of(doc.get(o)).is_some()).cloned().collect(),
        Some(o) if dict_of(o).is_some() => out.linked.extend(linked.cloned()),
        _ => {}
    }
    Ok(out)
}
fn write(doc: &mut Doc, mut f: Files) -> Result<()> {
    let root = doc.root_id()?;
    let mut names = doc.sub(doc.catalog()?, "Names").cloned().unwrap_or_default();
    names.remove(b"EmbeddedFiles");
    if !f.listed.is_empty() {
        f.listed.sort_by(|a, b| a.key.cmp(&b.key));
        let pair = |e: Entry| {
            let key = Object::String(e.key, lopdf::StringFormat::Literal);
            [e.whole.unwrap_or(key), e.spec]
        };
        let list = f.listed.into_iter().flat_map(pair).collect();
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
/// Takes away the files of the whole document because there are too many, and says which are gone with that.
fn give_up(doc: &mut Doc) -> Result<()> {
    let pinned = reach(doc, vec![], &doc.page_ids());
    let gone = reach(doc, roots(doc), &[]);
    unlist(doc)?;
    left_out(
        doc,
        gone.into_iter().filter(|g| !pinned.contains_key(&g.0)).map(|g| g.1),
    );
    Ok(())
}
/// Adds the files of another document, whose objects are here already.
pub(crate) fn add(doc: &mut Doc, new: Files) -> Result<()> {
    if new.is_empty() {
        return Ok(());
    }
    let mut all = files(doc)?;
    if !all.room(new.listed.len(), new.linked.len()) {
        return Err(FfError::invalid("the document holds too many attached files"));
    }
    all.listed.extend(new.listed);
    all.linked.extend(new.linked);
    write(doc, all)
}
/// Takes away the list and the links of the whole document. Files pinned to pages stay.
pub fn unlist(doc: &mut Doc) -> Result<()> {
    write(doc, Files::default())
}

/// The stem of a name and its ending, short enough to be saved with a number between them.
fn parts(name: &str) -> (String, String) {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.chars().count() <= 16 => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    if name.chars().count() > LETTERS {
        (stem.chars().take(LETTERS - 30).collect(), ext)
    } else {
        (stem.into(), ext)
    }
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
        t.keys.extend(f.listed.iter().map(|l| l.key.clone()));
        let all = f.listed.iter().map(|l| &l.spec).chain(&f.linked);
        t.names.extend(all.filter_map(|o| title(doc, dict_of(doc.get(o))?)));
        t
    }
    /// The name itself, or with a number like any other result: `list (2).csv`.
    fn name(&mut self, wanted: &str) -> String {
        let (stem, ext) = parts(wanted);
        // Long names that begin alike become the same short one, so they count on together.
        let short = format!("{stem}{ext}");
        let mut n = self.next.get(&short).copied().unwrap_or(1);
        loop {
            let s = if n == 1 {
                short.clone()
            } else {
                format!("{stem} ({n}){ext}")
            };
            n += 1;
            if self.names.insert(s.clone()) {
                self.next.insert(short, n);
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
    look: Look,
    /// One file can be described in several places and keeps one name in all of them.
    given: HashMap<(ObjectId, String), (String, ObjectId)>,
    renamed: Vec<String>,
    empty: Vec<String>,
}
impl Naming {
    fn new(taken: Taken) -> Self {
        Self {
            taken,
            look: Look::default(),
            given: HashMap::new(),
            renamed: vec![],
            empty: vec![],
        }
    }
    /// The object and name of one file, or nothing when its content is missing.
    fn place(&mut self, doc: &mut Doc, key: &[u8], o: &Object) -> Result<Option<(ObjectId, String)>> {
        let target = doc.get(o);
        // Other programs read a description only as a plain dictionary.
        let odd = target.as_stream().is_ok();
        let none = Dictionary::new();
        let spec = dict_of(target).unwrap_or(&none);
        let wanted = title(doc, spec)
            .or_else(|| brief(&Object::String(key.to_vec(), lopdf::StringFormat::Literal)))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "attachment".into());
        let Some(content) = self.look.packed(doc, spec) else {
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
        // One long description can stand in the list many times, so it is copied only when it changes.
        let copy = || {
            let mut spec = spec.clone();
            if odd {
                for k in ["Length", "Filter", "DecodeParms"] {
                    spec.remove(k.as_bytes());
                }
            }
            spec
        };
        let changed = (name != wanted).then(copy);
        let id = match (o, &known) {
            (Object::Reference(r), _) if !odd => *r,
            (_, Some(k)) => return Ok(Some((k.1, name))),
            _ => {
                let spec = copy();
                doc.d.add_object(spec)
            }
        };
        if let Some(mut spec) = changed {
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

fn entry(key: Vec<u8>, id: ObjectId) -> Entry {
    Entry {
        key,
        whole: None,
        spec: id.into(),
    }
}
/// Renames files with a name the other document uses already, before the two are combined.
pub(crate) fn prepare_merge(into: &Doc, other: &mut Doc) -> Result<()> {
    let (ours, theirs) = (files(into)?, files(other)?);
    if theirs.is_empty() {
        return unlist(other);
    }
    if theirs.over || !ours.room(theirs.listed.len(), theirs.linked.len()) {
        return give_up(other);
    }
    let mut n = Naming::new(Taken::of(into, &ours));
    let mut new = Files::default();
    let (mut moved, mut met) = (HashMap::new(), HashSet::new());
    for Entry { key, spec, .. } in theirs.listed {
        if let Some((id, name)) = n.place(other, &key, &spec)? {
            let k = n.taken.key(&key, &name);
            // A link means the first file with its key.
            if met.insert(key.clone()) && k != key {
                moved.insert(key, k.clone());
            }
            new.listed.push(entry(k, id));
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
                    if let Some(k) = moved.get(&n[..n.len().min(RAW)]) {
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
    let mut look = Look::default();
    let mut have: HashSet<ObjectId> = reach(doc, roots(doc), &[]).into_keys().collect();
    let specs: Vec<Object> = (specs.into_iter())
        .filter(|o| {
            let c = dict_of(doc.get(o)).and_then(|d| look.packed(doc, d));
            c.is_some_and(|c| have.insert(c))
        })
        .collect();
    if !all.room(specs.len(), 0) {
        let gone: Vec<String> = specs
            .iter()
            .filter_map(|o| Some(title_or(doc, dict_of(doc.get(o))?)))
            .collect();
        left_out(doc, gone);
        return Ok(vec![]);
    }
    let mut n = Naming::new(Taken::of(doc, &all));
    let mut new = Files::default();
    let mut names = vec![];
    for o in specs {
        if let Some((id, name)) = n.place(doc, b"", &o)? {
            new.listed.push(entry(n.taken.key(b"", &name), id));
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
        specs.extend(list("Annots").filter_map(|a| pinned(dict_of(doc.get(a))?)));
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
    if files(&doc)?.over {
        give_up(&mut doc)?;
    }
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

/// Places on the pages that play a file inside the document.
pub(crate) fn players(doc: &Doc) -> Result<HashSet<ObjectId>> {
    /// Each one is followed on its own. A sound document has a few.
    const FOLLOWED: usize = 500;
    let mut all = vec![];
    for p in doc.page_ids() {
        let list = doc.key(doc.dict(p)?, "Annots").and_then(|a| a.as_array().ok());
        all.extend(list.into_iter().flatten().filter(|o| {
            let kind = dict_of(doc.get(o)).and_then(|d| d.get(b"Subtype").ok()?.as_name().ok());
            matches!(kind, Some(b"Screen" | b"RichMedia"))
        }));
    }
    let many = all.len() > FOLLOWED;
    let holds = |o: &&Object| many || !reach(doc, vec![o], &[]).is_empty();
    Ok(all
        .into_iter()
        .filter(holds)
        .filter_map(|o| o.as_reference().ok())
        .collect())
}

/// Comments that were taken away can still be reached from their window with the text and from replies to them, which
/// would keep their words and the names of their files.
pub(crate) fn forget(doc: &mut Doc, gone: &HashSet<ObjectId>) -> Result<()> {
    if gone.is_empty() {
        return Ok(());
    }
    let leads = |d: &Dictionary, k: &[u8]| d.get(k).and_then(Object::as_reference).is_ok_and(|r| gone.contains(&r));
    for p in doc.page_ids() {
        let Some(mut list) = doc.key(doc.dict(p)?, "Annots").and_then(|a| a.as_array().ok()).cloned() else {
            continue;
        };
        list.retain(|o| {
            let window = |d: &Dictionary| d.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Popup");
            !doc.get(o).as_dict().is_ok_and(|d| window(d) && leads(d, b"Parent"))
        });
        for o in &mut list {
            if !doc.get(o).as_dict().is_ok_and(|d| leads(d, b"IRT")) {
                continue;
            }
            let d = match o {
                Object::Reference(id) => doc.dict_mut(*id)?,
                Object::Dictionary(d) => d,
                _ => continue,
            };
            d.remove(b"IRT");
            d.remove(b"RT");
        }
        doc.dict_mut(p)?.set("Annots", Object::Array(list));
    }
    Ok(())
}

/// Keys that only a description of a file has. `F` and the like can mean something else in other places.
const OWN: [&str; 4] = ["EF", "RF", "Desc", "AFRelationship"];

/// Whether a warning is about files that stay. It is no longer true once they are taken away.
pub fn stays(w: &Warning) -> bool {
    matches!(
        w.code.as_str(),
        "attachments-moved" | "attachments-found" | "attachments-renamed" | "attachments-in-every-part"
    )
}
/// Takes away every description of an attached file with its content, wherever it stands, and the list of the
/// document. Nothing is given out when one is left.
pub fn remove(doc: &mut Doc) -> Result<()> {
    doc.warnings.retain(|w| !stays(w));
    let (mut look, mut holders) = (Look::default(), vec![]);
    let (mut seen, mut emptied) = (HashSet::new(), HashSet::new());
    for (id, o) in &doc.d.objects {
        let mut found = vec![];
        within(doc, o, &mut look, &mut found);
        if !found.is_empty() {
            holders.push(*id);
        }
        emptied.extend(found.into_iter().flat_map(|d| contents(doc, d, &mut seen)));
    }
    unlist(doc)?;
    let mut new = vec![];
    for id in holders {
        let Some(mut o) = doc.d.objects.get(&id).cloned() else {
            continue;
        };
        let mut todo = vec![&mut o];
        while let Some(o) = todo.pop() {
            let d = match o {
                Object::Array(a) => {
                    todo.extend(a);
                    continue;
                }
                Object::Dictionary(d) => d,
                Object::Stream(s) => &mut s.dict,
                _ => continue,
            };
            if look.describes(doc, d) {
                if is_spec(d) {
                    *d = Dictionary::new();
                    continue;
                }
                let text = |k: &&str| matches!(doc.key(d, k), Some(Object::String(..)));
                let named: Vec<&str> = KEYS.iter().copied().filter(text).collect();
                for k in OWN.into_iter().chain(named) {
                    d.remove(k.as_bytes());
                }
            }
            todo.extend(d.iter_mut().map(|e| e.1));
        }
        new.push((id, o));
    }
    doc.d.objects.extend(new);
    // Something else can lead to the content as well. A picture on a page stays, even if it is attached too.
    for (id, o) in &mut doc.d.objects {
        let Object::Stream(s) = o else { continue };
        let shown = ["Image", "Form"].iter().any(|k| {
            s.dict
                .get(b"Subtype")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == k.as_bytes())
        });
        let other = s.dict.has(b"Type") && !s.dict.has_type(b"EmbeddedFile");
        if marked(s) || emptied.contains(id) && !shown && !other {
            *s = Stream::new(Dictionary::new(), vec![]);
        }
    }
    if names(doc).is_empty() && held(doc).is_empty() {
        Ok(())
    } else {
        Err(FfError::verify("an attached file could not be removed"))
    }
}

/// Puts files into the list that are still in a damaged document, but that nothing leads to any more.
pub(crate) fn gather(doc: &mut Doc) -> Result<()> {
    let there = held(doc);
    let (mut look, mut specs, mut lost) = (Look::default(), vec![], vec![]);
    for d in described(doc) {
        match look.packed(doc, d) {
            Some(id) if there.contains_key(&id) => {}
            Some(_) if specs.len() < MOST => specs.push(Object::Dictionary(d.clone())),
            _ => lost.extend(title(doc, d)),
        }
    }
    let found = list(doc, specs)?;
    tell(doc, "attachments-found", found);
    left_out(doc, lost);
    Ok(())
}

/// How the attached files are locked, as the document's own settings say. The reader removes those settings, so
/// they are read again from the place where they stand.
fn lock_of_files(doc: &Doc, source: &[u8]) -> Option<Vec<u8>> {
    let id = doc.d.encryption_state.as_ref()?.encrypt_object_id()?;
    let Some(XrefEntry::Normal { offset, .. }) = doc.d.reference_table.get(id.0) else {
        return None;
    };
    let start = source.windows(5).position(|w| w == b"%PDF-")? + *offset as usize;
    let rest = source.get(start..source.len().min(start.saturating_add(1 << 16)))?;
    let rest = &rest[..rest.windows(6).position(|w| w == b"endobj")? + 6];
    // The settings alone make a document that the reader understands.
    let mut b = b"%PDF-1.7\n".to_vec();
    let at = b.len();
    b.extend(rest);
    let table = b.len() + 1;
    b.extend(
        format!(
            "\nxref\n{} 1\n{at:010} {:05} n \ntrailer\n<</Size {}/Root {} {} R>>\nstartxref\n{table}\n%%EOF",
            id.0,
            id.1,
            u64::from(id.0) + 1,
            id.0,
            id.1
        )
        .bytes(),
    );
    let own = lopdf::Document::load_mem(&b).ok()?;
    let way = own.get_dictionary(id).ok()?.get(b"EFF").ok()?;
    Some(doc.get(way).as_name().ok()?.to_vec())
}
/// Whether content can be what its packing says. Content that is still locked looks like noise.
fn sound(packing: Option<&Vec<u8>>, b: &[u8]) -> Option<bool> {
    match packing.map(Vec::as_slice) {
        Some(b"FlateDecode" | b"Fl") => Some(match b {
            [a, c, ..] => a & 15 == 8 && (u16::from(*a) << 8 | u16::from(*c)) % 31 == 0,
            _ => b.is_empty(),
        }),
        _ => None,
    }
}
/// Some documents lock only their attached files, or lock those in another way than the pages. The reader leaves
/// such files locked, and a result is saved without the key, so nobody could open them any more.
pub(crate) fn unlock(doc: &mut Doc, source: &[u8]) {
    const NONE: &[u8] = b"Identity";
    let Some(state) = doc.d.encryption_state.clone() else {
        return;
    };
    // The usual way for everything was applied already.
    let usual = match state.default_stream_filter() {
        b"" => NONE,
        u => u,
    };
    let (mut seen, mut all) = (HashSet::new(), BTreeMap::new());
    for d in described(doc) {
        for id in contents(doc, d, &mut seen) {
            all.entry(id).or_insert_with(|| title_or(doc, d));
        }
    }
    if all.is_empty() {
        return;
    }
    let general = lock_of_files(doc, source);
    let mut locked = vec![];
    for (id, name) in all {
        let Ok(Object::Stream(s)) = doc.d.get_object_mut(id) else {
            continue;
        };
        let mut filters: Vec<Vec<u8>> = s
            .filters()
            .map(|f| f.into_iter().map(<[u8]>::to_vec).collect())
            .unwrap_or_default();
        let own = filters.iter().position(|f| f == b"Crypt");
        let way = match (own, s.dict.get(b"DecodeParms")) {
            (Some(i), Ok(Object::Array(a))) => a
                .get(i)
                .and_then(|p| p.as_dict().ok()?.get(b"Name").ok()?.as_name().ok())
                .map(<[u8]>::to_vec),
            (Some(_), _) => None,
            (None, _) => general.clone(),
        };
        if let Some(i) = own {
            filters.remove(i);
        }
        let way = way.unwrap_or_else(|| usual.to_vec());
        if way != usual {
            let is = |b: &[u8]| sound(filters.first(), b);
            // What went through the wrong lock can't be brought back, unless that did nothing.
            let plain = (usual == NONE)
                .then(|| state.crypt_filters().get(&way))
                .flatten()
                .and_then(|f| {
                    let key = f.compute_key(state.file_encryption_key(), id).ok()?;
                    f.decrypt(&key, &s.content).ok().filter(|p| is(p) != Some(false))
                });
            if let Some(p) = plain {
                s.set_content(p);
            } else if is(&s.content) != Some(true) {
                locked.push(name);
                continue;
            }
        }
        let Some(i) = own else { continue };
        if let Ok(Object::Array(a)) = s.dict.get_mut(b"DecodeParms") {
            if i < a.len() {
                a.remove(i);
            }
        }
        if filters.is_empty() || !matches!(s.dict.get(b"DecodeParms"), Ok(Object::Array(_))) {
            s.dict.remove(b"DecodeParms");
        }
        if filters.is_empty() {
            s.dict.remove(b"Filter");
        } else {
            let rest = filters.into_iter().map(Object::Name).collect();
            s.dict.set("Filter", Object::Array(rest));
        }
    }
    tell(doc, "attachments-locked", locked);
}
