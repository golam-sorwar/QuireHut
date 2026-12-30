//! Headers and footers. Each line has a left, a middle and a right part.
//! What this does not know keeps the bytes of the file, also when the words next to it change.
use super::{append, bad, format, has, picture, privacy, rels, run, set, tree, x, xml, Node, Parts, Result};
use super::{rich::Piece, Block, HEAD, REL, RELS, TYPES, W};
use roxmltree::Document;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

const V: &str = "urn:schemas-microsoft-com:vml";
/// Longer ones are kept as they are.
const LINES: usize = 12;
const LETTERS: usize = 2000;
/// Pictures of a file that are shown while writing, and the most a new one can take of a page: seven centimetres.
const SHOWN: usize = 12;
const TALL: u64 = 2_520_000;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    pub left: Vec<Piece>,
    pub middle: Vec<Piece>,
    pub right: Vec<Piece>,
}
impl Line {
    fn zones(&self) -> [&Vec<Piece>; 3] {
        [&self.left, &self.middle, &self.right]
    }
    /// A line with more than one part stands at places that follow the width of the paper.
    fn stops(&self) -> bool {
        self.zones().iter().filter(|z| !z.is_empty()).count() > 1
    }
}
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Edge {
    /// The part of the file it comes from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    pub lines: Vec<Line>,
    /// A line between it and the text.
    pub rule: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watermark: Option<String>,
    /// It has a table or something else that is not changed here. `shown` are its words.
    pub kept: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub shown: String,
}
/// The usual one, the one of the first page and the one of pages with an even number.
/// Without one, a section goes on with that of the section before.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Edges {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usual: Option<Edge>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first: Option<Edge>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub even: Option<Edge>,
}
impl Edges {
    fn all(&self) -> [(&'static str, &Option<Edge>); 3] {
        [("default", &self.usual), ("first", &self.first), ("even", &self.even)]
    }
    fn named(&mut self, kind: &str) -> &mut Option<Edge> {
        match kind {
            "first" => &mut self.first,
            "even" => &mut self.even,
            _ => &mut self.usual,
        }
    }
}

/// What a piece was in the file: its bytes, and the letters that lend it their look.
struct Origin {
    piece: Piece,
    range: Range<usize>,
    donor: Option<usize>,
    split: bool,
    /// The beginning of its field with the code of the file, which can say how a date is written.
    code: Option<String>,
    /// The controls of its line that it is in, from the outside.
    within: Vec<usize>,
    line: usize,
}
/// A content control of Word around words or lines, such as a box to choose a date in. These are the bytes before
/// and behind what it holds.
struct Control {
    open: Range<usize>,
    close: Range<usize>,
}
impl Control {
    fn read(sdt: Node<'_, '_>, inside: Node<'_, '_>) -> Option<Self> {
        Some(Self {
            open: sdt.range().start..inside.first_child()?.range().start,
            close: inside.last_child()?.range().end..sdt.range().end,
        })
    }
}
#[derive(Default)]
struct Source {
    edge: Edge,
    path: String,
    raw: String,
    lines: Vec<Range<usize>>,
    frames: Vec<Frame>,
    controls: Vec<Control>,
    /// The controls that each line is in, from the outside.
    holds: Vec<Vec<usize>>,
    /// Marks of places behind the last line.
    after: String,
    origins: HashMap<usize, Origin>,
    /// The bytes of the watermark and the line it is in.
    mark: Option<(usize, Range<usize>)>,
}
type Stops = Vec<(String, i32)>;
/// What stands in a line of the file besides its words. It stays when the words change.
#[derive(Clone, Default)]
struct Frame {
    /// The tabs before the left, middle and right part, and behind the last one.
    gaps: [String; 3],
    tail: String,
    /// Marks of places in the text before this line, and those that begin and end in it.
    before: String,
    marks: [String; 2],
}
struct New {
    id: usize,
    clean: Vec<u8>,
}
impl New {
    fn target(id: usize) -> String {
        format!("media/header{id}.png")
    }
    fn name(id: usize) -> String {
        format!("rHeaderPicture{id}")
    }
}
/// The pictures that a part names, each by the place of its run.
fn seen(parts: &Parts, path: &str, source: &mut Source, left: &mut usize) -> Option<()> {
    const BLIP: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
    let doc = tree(&source.raw).ok()?;
    let names = tree(xml(parts, &relations(path)).ok()?).ok()?;
    for (at, origin) in &mut source.origins {
        let run = doc
            .descendants()
            .find(|n| n.range().start == *at && n.has_tag_name((W, "r")));
        let Some(run) = run.filter(|_| origin.piece.field.as_deref() == Some("kept") && *left > 0) else {
            continue;
        };
        let mut blips = run.descendants().filter(|n| n.has_tag_name((BLIP, "blip")));
        let (Some(one), None) = (blips.next(), blips.next()) else {
            continue;
        };
        let target = one.attribute((REL, "embed")).and_then(|id| {
            let r = names
                .root_element()
                .children()
                .find(|r| r.attribute("Id") == Some(id))?;
            r.attribute("Target").filter(|_| r.attribute("TargetMode").is_none())
        });
        let Some(name) = target.filter(|t| t.starts_with("media/") && !t.contains("..")) else {
            continue;
        };
        let Some(data) = parts.iter().find(|p| p.0 == format!("word/{name}")) else {
            continue;
        };
        let find = |name: &str| run.descendants().find(|n| n.tag_name().name() == name);
        let wide = find("extent").and_then(|n| n.attribute("cx")?.parse().ok());
        let said = find("docPr").and_then(|n| n.attribute("descr")).unwrap_or_default();
        *left -= 1;
        origin.piece.picture = picture::small(&data.1, wide, said);
        let zones = |l: &'_ mut Line| [&mut l.left, &mut l.middle, &mut l.right].map(std::mem::take);
        for line in &mut source.edge.lines {
            let [left, middle, right] = zones(line).map(|mut zone| {
                for p in zone.iter_mut().filter(|p| p.origin == Some(*at)) {
                    p.picture = origin.piece.picture.clone();
                }
                zone
            });
            *line = Line { left, middle, right };
        }
    }
    Some(())
}
#[derive(Default)]
pub(super) struct Desk {
    sources: HashMap<String, Source>,
    styles: HashMap<String, (Option<String>, Stops)>,
    /// How many sections use a part.
    uses: HashMap<String, usize>,
    relations: String,
    written: Vec<(String, String, Option<String>)>,
    /// New pictures with the part they are in.
    pictures: Vec<(String, New)>,
    links: String,
    types: String,
    taken: HashSet<String>,
    /// The names that headers and footers have for their pictures.
    names: HashSet<String>,
    next: usize,
}

fn kid<'a, 'b>(n: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    n.children().find(|c| c.has_tag_name((W, name)))
}
fn val<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    kid(n, name)?.attribute((W, "val"))
}
fn stops(props: Option<Node<'_, '_>>) -> Stops {
    props
        .and_then(|p| kid(p, "tabs"))
        .into_iter()
        .flat_map(|t| t.children().filter(|n| n.has_tag_name((W, "tab"))))
        .filter_map(|t| {
            let at = t.attribute((W, "pos"))?.parse().ok()?;
            Some((t.attribute((W, "val")).unwrap_or("left").to_owned(), at))
        })
        .collect()
}
fn words(n: Node<'_, '_>) -> String {
    n.descendants()
        .filter(|n| n.has_tag_name((W, "t")))
        .filter_map(|n| n.text())
        .collect()
}
/// The field behind a code of Word, when it has no switch that would be lost.
fn field(code: &str) -> Option<&'static str> {
    let code = code.replace("\\* MERGEFORMAT", "");
    let code = code.trim();
    let (name, rest) = code.split_once(char::is_whitespace).unwrap_or((code, ""));
    let name = name.to_ascii_uppercase();
    if !rest.trim().is_empty() && name != "DATE" {
        return None;
    }
    Some(match name.as_str() {
        "PAGE" => "page",
        "NUMPAGES" => "pages",
        "DATE" => "date",
        "TITLE" => "title",
        "FILENAME" => "file",
        "AUTHOR" => "author",
        _ => return None,
    })
}
fn code(field: &str) -> Option<&'static str> {
    Some(match field {
        "page" => "PAGE",
        "pages" => "NUMPAGES",
        "date" => "DATE \\@ \"d MMMM yyyy\"",
        "title" => "TITLE",
        "file" => "FILENAME",
        "author" => "AUTHOR",
        _ => return None,
    })
}
/// The words of a watermark, which Word draws as large letters behind the text.
fn drawn<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    n.descendants()
        .filter(|t| t.has_tag_name((V, "textpath")))
        .find_map(|t| t.attribute("string"))
}
/// The controls around the lines while they are read.
#[derive(Default)]
struct Holds {
    controls: Vec<Control>,
    lines: Vec<Vec<usize>>,
    now: Vec<usize>,
}
/// Paragraphs, also those in a box that Word puts around a page number. Nothing when there is more.
fn paragraphs<'a, 'b>(n: Node<'a, 'b>, out: &mut Vec<Node<'a, 'b>>, holds: &mut Holds, depth: usize) -> Option<()> {
    for c in n.children().filter(Node::is_element) {
        match c.tag_name().name() {
            _ if c.tag_name().namespace() != Some(W) => return None,
            "p" => {
                out.push(c);
                holds.lines.push(holds.now.clone());
            }
            "bookmarkStart" | "bookmarkEnd" | "proofErr" => {}
            "sdt" if depth < 4 && !bound(c) => {
                let inside = kid(c, "sdtContent")?;
                holds.now.push(holds.controls.len());
                holds.controls.push(Control::read(c, inside)?);
                paragraphs(inside, out, holds, depth + 1)?;
                holds.now.pop();
            }
            _ => return None,
        }
    }
    Some(())
}
fn bound(sdt: Node<'_, '_>) -> bool {
    sdt.descendants().any(|n| n.tag_name().name() == "dataBinding")
}
/// Whether a field keeps the words it has.
fn locked(field: Node<'_, '_>) -> bool {
    matches!(field.attribute((W, "fldLock")), Some("1" | "true" | "on"))
}
enum Token {
    Piece(Box<Origin>),
    /// With its bytes and the controls it is in.
    Tab(String, Vec<usize>),
    Zone(usize, String, Vec<usize>),
}
/// A field that is written with several runs.
#[derive(Default)]
struct Open {
    start: usize,
    code: String,
    text: String,
    donor: Option<usize>,
    result: bool,
    depth: usize,
    /// It has another field in its code.
    nested: bool,
    locked: bool,
}
struct Reader<'a> {
    src: &'a str,
    controls: Vec<Control>,
    within: Vec<usize>,
    line: usize,
    /// Controls without words, which stay at the end of the line.
    empty: String,
    tokens: Vec<Token>,
    open: Option<Open>,
    mark: Option<(&'a str, Range<usize>)>,
}
impl<'a> Reader<'a> {
    fn kept(&mut self, n: Node<'a, '_>) {
        let text = words(n);
        self.push(
            Piece {
                text: if text.is_empty() { "Picture".into() } else { text },
                field: Some("kept".into()),
                ..Default::default()
            },
            n.range(),
            None,
        );
    }
    fn push(&mut self, mut piece: Piece, range: Range<usize>, donor: Option<usize>) {
        piece.origin = Some(range.start);
        self.tokens.push(Token::Piece(Box::new(Origin {
            piece,
            range,
            donor,
            split: false,
            code: None,
            within: self.within.clone(),
            line: self.line,
        })));
    }
    /// Keeps the code of the field that was read last.
    fn code(&mut self, code: &str, locked: bool) {
        let lock = if locked { " w:fldLock=\"1\"" } else { "" };
        if let Some(Token::Piece(o)) = self.tokens.last_mut() {
            o.code = Some(format!("<w:fldSimple w:instr=\"{}\"{lock}>", x(code)));
        }
    }
    fn control(&mut self, sdt: Node<'a, '_>, depth: usize) -> Option<()> {
        let inside = kid(sdt, "sdtContent")?;
        let (tokens, marked, empty) = (self.tokens.len(), self.mark.is_some(), self.empty.len());
        if let Some(control) = Control::read(sdt, inside) {
            self.within.push(self.controls.len());
            self.controls.push(control);
            self.inside(inside, depth + 1)?;
            self.within.pop();
        }
        // A field that goes on behind the control can't be written again.
        if self.open.is_some() {
            return None;
        }
        // A control around a watermark and nothing else goes with it.
        let mut within = inside.children().filter(Node::is_element);
        let alone = within.next().filter(|_| within.next().is_none()).map(|n| n.range());
        let holds = |m: &&mut (&str, Range<usize>)| !marked && alone == Some(m.1.clone());
        if let Some((_, range)) = self.mark.as_mut().filter(holds) {
            *range = sdt.range();
        } else if self.tokens.len() == tokens
            && self.mark.is_some() == marked
            && !sdt
                .descendants()
                .any(|n| matches!(n.tag_name().name(), "bookmarkStart" | "bookmarkEnd"))
        {
            // Those inside of it are in its bytes.
            self.empty.truncate(empty);
            self.empty.push_str(&self.src[sdt.range()]);
        }
        Some(())
    }
    fn inside(&mut self, n: Node<'a, '_>, depth: usize) -> Option<()> {
        for c in n.children().filter(Node::is_element) {
            let name = c.tag_name().name();
            if self.open.is_some() && name != "r" {
                return None;
            }
            match name {
                _ if c.tag_name().namespace() != Some(W) => return None,
                "pPr" | "bookmarkStart" | "bookmarkEnd" | "proofErr" => {}
                "sdt" if depth < 4 && !bound(c) => self.control(c, depth)?,
                "fldSimple" => {
                    let first = kid(c, "r");
                    let code = c.attribute((W, "instr")).unwrap_or_default();
                    match field(code) {
                        Some(name) => {
                            self.push(
                                Piece {
                                    text: words(c),
                                    field: Some(name.into()),
                                    format: first.and_then(format::read),
                                    ..Default::default()
                                },
                                c.range(),
                                first.map(|r| r.range().start),
                            );
                            self.code(code, locked(c));
                        }
                        None => self.kept(c),
                    }
                }
                "r" => self.run(c)?,
                "ins" | "del" | "moveFrom" | "moveTo" => return None,
                _ => self.kept(c),
            }
        }
        Some(())
    }
    fn run(&mut self, r: Node<'a, '_>) -> Option<()> {
        let signs = || r.children().filter(|n| n.has_tag_name((W, "fldChar")));
        if self.open.is_some() || signs().next().is_some() {
            return self.complex(r);
        }
        if let Some(text) = drawn(r) {
            if self.mark.replace((text, r.range())).is_some() {
                return None;
            }
            return Some(());
        }
        let plain = |n: &Node<'_, '_>| {
            n.tag_name().namespace() == Some(W)
                && matches!(
                    n.tag_name().name(),
                    "rPr" | "t" | "tab" | "ptab" | "br" | "cr" | "lastRenderedPageBreak" | "noBreakHyphen"
                )
        };
        if !r.children().filter(Node::is_element).all(|n| plain(&n)) {
            self.kept(r);
            return Some(());
        }
        let look = format::read(r);
        let from = self.tokens.len();
        let mut text = String::new();
        let flush = |me: &mut Self, text: &mut String| {
            if !text.is_empty() {
                let piece = Piece {
                    text: std::mem::take(text),
                    format: look.clone(),
                    ..Default::default()
                };
                me.push(piece, r.range(), Some(r.range().start));
            }
        };
        let props = kid(r, "rPr").map_or("", |n| &self.src[n.range()]);
        let raw = |n: Node<'_, '_>| format!("<w:r>{props}{}</w:r>", &self.src[n.range()]);
        for n in r.children().filter(Node::is_element) {
            match n.tag_name().name() {
                "t" => text.push_str(n.text().unwrap_or_default()),
                "br" | "cr" => text.push('\n'),
                "noBreakHyphen" => text.push('\u{2011}'),
                "tab" => {
                    flush(self, &mut text);
                    self.tokens.push(Token::Tab(raw(n), self.within.clone()));
                }
                "ptab" => {
                    flush(self, &mut text);
                    let within = self.within.clone();
                    self.tokens.push(match n.attribute((W, "alignment")) {
                        Some("center") => Token::Zone(1, raw(n), within),
                        Some("right") => Token::Zone(2, raw(n), within),
                        _ => Token::Tab(raw(n), within),
                    });
                }
                _ => {}
            }
        }
        flush(self, &mut text);
        if self.tokens.len() > from + 1 {
            for t in &mut self.tokens[from..] {
                if let Token::Piece(o) = t {
                    o.split = true;
                }
            }
        }
        Some(())
    }
    fn complex(&mut self, r: Node<'a, '_>) -> Option<()> {
        for n in r.children().filter(Node::is_element) {
            match n.tag_name().name() {
                "fldChar" => match n.attribute((W, "fldCharType")) {
                    Some("begin") => match &mut self.open {
                        Some(o) => {
                            o.depth += 1;
                            o.nested = true;
                        }
                        None => {
                            self.open = Some(Open {
                                start: r.range().start,
                                locked: locked(n),
                                ..Default::default()
                            })
                        }
                    },
                    Some("separate") => {
                        let o = self.open.as_mut()?;
                        o.result |= o.depth == 0;
                    }
                    Some("end") => {
                        let o = self.open.as_mut()?;
                        if o.depth > 0 {
                            o.depth -= 1;
                            o.code.push('?');
                            continue;
                        }
                        // Words behind the end in the same run would be lost.
                        if n.next_siblings().skip(1).any(|s| s.is_element()) {
                            return None;
                        }
                        let o = self.open.take()?;
                        let name = field(&o.code).unwrap_or("kept");
                        let donor = o
                            .donor
                            .and_then(|at| r.parent()?.children().find(|c| c.is_element() && c.range().start == at));
                        self.push(
                            Piece {
                                text: o.text,
                                field: Some(name.into()),
                                format: donor.and_then(format::read),
                                ..Default::default()
                            },
                            o.start..r.range().end,
                            o.donor,
                        );
                        // The words around a field in the code say nothing without it.
                        if !o.nested {
                            self.code(&o.code, o.locked);
                        }
                    }
                    _ => return None,
                },
                "rPr" | "lastRenderedPageBreak" => {}
                "instrText" => {
                    let o = self.open.as_mut()?;
                    o.code.push_str(n.text().unwrap_or_default());
                }
                "t" => {
                    let o = self.open.as_mut()?;
                    if !o.result {
                        return None;
                    }
                    o.donor.get_or_insert(r.range().start);
                    o.text.push_str(n.text().unwrap_or_default());
                }
                _ => return None,
            }
        }
        Some(())
    }
}

/// What the controls of a part hold is written into them again.
struct Wraps<'a> {
    old: &'a Source,
    doc: Option<&'a Document<'a>>,
    /// Controls that got other words.
    changed: Vec<bool>,
    used: HashSet<usize>,
    open: Vec<usize>,
}
impl<'a> Wraps<'a> {
    /// `claims` says which line of the file each line is.
    fn new(old: &'a Source, doc: Option<&'a Document<'a>>, lines: &[Line], claims: &[Option<usize>]) -> Self {
        let said = |lines: &[Line], claims: &[Option<usize>]| {
            let mut all = vec![String::new(); old.controls.len()];
            for (i, line) in lines.iter().enumerate() {
                let around = old.around(claims, i);
                // A line that is new counts, also without words.
                if claims[i].is_none() {
                    around.iter().for_each(|c| all[*c].push('\n'));
                }
                let pieces: Vec<&Piece> = line.zones().into_iter().flatten().collect();
                let origin = |p: &&Piece| p.origin.and_then(|at| old.origins.get(&at));
                let hold = |p: &&Piece| origin(p).map(|o| o.within.as_slice());
                // What the last piece from the file before each one is in.
                let mut last = None;
                for (n, p) in pieces.iter().enumerate() {
                    let (outer, inner) = match origin(p) {
                        Some(o) => {
                            last = hold(p);
                            (old.holds.get(o.line).map_or(&[][..], Vec::as_slice), &o.within[..])
                        }
                        // One without a place in the file goes where both of its neighbours are.
                        None => (around, shared(last, pieces[n + 1..].iter().find_map(hold))),
                    };
                    for c in outer.iter().chain(inner) {
                        all[*c].push_str(&p.text);
                    }
                }
            }
            all
        };
        let same: Vec<_> = (0..old.edge.lines.len()).map(Some).collect();
        let (before, now) = (said(&old.edge.lines, &same), said(lines, claims));
        Self {
            old,
            doc,
            changed: before.iter().zip(&now).map(|(a, b)| a != b).collect(),
            used: HashSet::new(),
            open: vec![],
        }
    }
    /// Ends and begins controls, so that what comes next is in these. The first `floor` stay as they are.
    fn go(&mut self, floor: usize, to: &[usize], out: &mut String) {
        let floor = floor.min(self.open.len());
        let same = floor + self.open[floor..].iter().zip(to).take_while(|(a, b)| a == b).count();
        for control in self.open.drain(same..).rev() {
            out.push_str(&self.old.raw[self.old.controls[control].close.clone()]);
        }
        for control in &to[same - floor..] {
            // One that has ended does not begin again. Its number stands for one place.
            if !self.used.insert(*control) {
                break;
            }
            let c = &self.old.controls[*control];
            match self.doc.filter(|_| self.changed[*control]) {
                Some(doc) => out.push_str(&other_words(doc, &self.old.raw, c)),
                None => out.push_str(&self.old.raw[c.open.clone()]),
            }
            self.open.push(*control);
        }
    }
}
/// The beginning of a control whose words are no longer those of the file. They are no hint what to type there, and no
/// longer the day that was chosen.
fn other_words(doc: &Document<'_>, raw: &str, control: &Control) -> String {
    let props = doc
        .descendants()
        .find(|n| n.range().start == control.open.start && n.has_tag_name((W, "sdt")))
        .and_then(|n| kid(n, "sdtPr"));
    let mut gone: Vec<Range<usize>> = vec![];
    for n in props.into_iter().flat_map(|p| p.children()) {
        if n.has_tag_name((W, "showingPlcHdr")) {
            gone.push(n.range());
        } else if n.has_tag_name((W, "date")) {
            let day = n.attributes().find(|a| a.name() == "fullDate");
            gone.extend(day.map(|a| a.range()));
        }
    }
    let mut out = raw[control.open.clone()].to_owned();
    for r in gone.into_iter().rev() {
        out.replace_range(r.start - control.open.start..r.end - control.open.start, "");
    }
    out
}
impl Source {
    /// The controls around a line. A new one is in a control when the lines before and behind it are.
    fn around(&self, claims: &[Option<usize>], i: usize) -> &[usize] {
        let hold = |i: usize| Some(self.holds.get(claims[i]?)?.as_slice());
        hold(i).unwrap_or_else(|| {
            let next = (i + 1..claims.len()).find_map(hold);
            shared((0..i).rev().find_map(hold), next)
        })
    }
}
/// The controls that both have in common, from the outside.
fn shared<'a>(a: Option<&'a [usize]>, b: Option<&[usize]>) -> &'a [usize] {
    let (a, b) = (a.unwrap_or_default(), b.unwrap_or_default());
    &a[..a.iter().zip(b).take_while(|(a, b)| a == b).count()]
}

impl Desk {
    pub(super) fn open(parts: &Parts, sections: &[Node<'_, '_>], hidden: &privacy::Styles) -> Result<Self> {
        let mut desk = Self::default();
        if has(parts, RELS) {
            desk.relations = xml(parts, RELS)?.to_owned();
        }
        if has(parts, "word/styles.xml") {
            let doc = tree(xml(parts, "word/styles.xml")?)?;
            for s in doc.root_element().children().filter(|n| n.has_tag_name((W, "style"))) {
                if let Some(id) = s.attribute((W, "styleId")) {
                    let base = val(s, "basedOn").map(str::to_owned);
                    desk.styles.insert(id.into(), (base, stops(kid(s, "pPr"))));
                }
            }
        }
        for p in parts {
            desk.taken.insert(p.0.to_ascii_lowercase());
            let ours = ["word/_rels/header", "word/_rels/footer"];
            if ours.iter().any(|o| p.0.starts_with(o)) {
                let doc = tree(xml(parts, &p.0)?)?;
                let ids = doc.root_element().children().filter_map(|n| n.attribute("Id"));
                desk.names.extend(ids.map(str::to_owned));
            }
        }
        let raw = desk.relations.clone();
        let doc = if raw.is_empty() { None } else { Some(tree(&raw)?) };
        let mut left = SHOWN;
        for n in sections.iter().flat_map(|s| s.children()) {
            let kind = match n.tag_name().name() {
                "headerReference" => "header",
                "footerReference" => "footer",
                _ => continue,
            };
            let Some(id) = n.attribute((REL, "id")) else { continue };
            if desk.sources.contains_key(id) {
                continue;
            }
            let path = doc.as_ref().and_then(|d| {
                let r = d.root_element().children().find(|r| r.attribute("Id") == Some(id))?;
                let ours = r.attribute("TargetMode").is_none() && r.attribute("Type")?.ends_with(&format!("/{kind}"));
                let name = r.attribute("Target")?.trim_start_matches("/word/");
                let simple =
                    name.ends_with(".xml") && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c));
                (ours && simple).then(|| format!("word/{name}"))
            });
            let mut source = path
                .filter(|p| parts.iter().any(|(name, data)| name == p && data.len() <= 1 << 20))
                .and_then(|path| {
                    let raw = xml(parts, &path).ok()?.to_owned();
                    let mut source = desk.source(kind, &raw, hidden).map(|s| Source { raw, ..s })?;
                    let _ = seen(parts, &path, &mut source, &mut left);
                    Some(Source { path, ..source })
                })
                .unwrap_or_else(|| Source {
                    edge: Edge {
                        kept: true,
                        ..Default::default()
                    },
                    ..Default::default()
                });
            source.edge.part = Some(id.to_owned());
            desk.sources.insert(id.to_owned(), source);
        }
        Ok(desk)
    }
    /// The tab stops of a paragraph with those of its style.
    fn stops(&self, props: Option<Node<'_, '_>>) -> (Stops, Stops) {
        let mut chain = vec![];
        let mut id = props.and_then(|p| val(p, "pStyle"));
        while let Some((base, own)) = id.and_then(|i| self.styles.get(i)) {
            chain.push(own);
            id = base.as_deref();
            if chain.len() > 10 {
                break;
            }
        }
        let mut style: Stops = vec![];
        let add = |all: &mut Stops, own: &Stops| {
            for (kind, at) in own {
                all.retain(|s| s.1 != *at);
                if kind != "clear" {
                    all.push((kind.clone(), *at));
                }
            }
        };
        chain.iter().rev().for_each(|own| add(&mut style, own));
        let mut all = style.clone();
        add(&mut all, &stops(props));
        all.sort_by_key(|s| s.1);
        (style, all)
    }
    fn source(&self, kind: &str, raw: &str, hidden: &privacy::Styles) -> Option<Source> {
        let doc = tree(raw).ok()?;
        let root = doc.root_element();
        let private = hidden.hidden(root);
        let secret = root.descendants().any(|n| private.contains(n));
        let kept = || {
            let mut shown = String::new();
            if !secret {
                for p in root.descendants().filter(|n| n.has_tag_name((W, "p"))) {
                    let text = words(p);
                    if !text.is_empty() && !p.descendants().skip(1).any(|n| n.has_tag_name((W, "p"))) {
                        let gap = if shown.is_empty() { "" } else { " · " };
                        shown.push_str(&format!("{gap}{text}"));
                    }
                }
            }
            Source {
                edge: Edge {
                    kept: true,
                    shown: shown.chars().take(300).collect(),
                    watermark: drawn(root).map(str::to_owned),
                    ..Default::default()
                },
                mark: root
                    .descendants()
                    .find(|n| n.has_tag_name((W, "r")) && drawn(*n).is_some())
                    .map(|n| (0, n.range())),
                ..Default::default()
            }
        };
        let (mut found, mut holds) = (vec![], Holds::default());
        if secret || paragraphs(root, &mut found, &mut holds, 0).is_none() || found.len() > LINES {
            return Some(kept());
        }
        let mut out = Source {
            controls: holds.controls,
            holds: holds.lines,
            ..Default::default()
        };
        let mut letters = 0;
        for (i, p) in found.iter().enumerate() {
            let mut r = Reader {
                src: raw,
                controls: std::mem::take(&mut out.controls),
                within: vec![],
                line: i,
                empty: String::new(),
                tokens: vec![],
                open: None,
                mark: None,
            };
            if r.inside(*p, 0).is_none() || r.open.is_some() {
                return Some(kept());
            }
            if let Some((text, range)) = r.mark {
                if out.mark.replace((i, range)).is_some() {
                    return Some(kept());
                }
                out.edge.watermark = Some(text.to_owned());
            }
            out.controls = r.controls;
            let props = kid(*p, "pPr");
            let mut stops = self.stops(props).1.into_iter();
            let mut line = Line::default();
            let moves = r.tokens.iter().any(|t| !matches!(t, Token::Piece(_)));
            let mut zone = match props.and_then(|p| val(p, "jc")) {
                Some("center") if !moves => 1,
                Some("right" | "end") if !moves => 2,
                _ => 0,
            };
            let mut frame = Frame::default();
            // Tabs that lead to another part, and those without a place of their own, which stay a part of the words.
            let (mut ways, mut held, mut places) = (String::new(), Vec::<String>::new(), vec![]);
            for t in r.tokens {
                let (to, tab, within) = match t {
                    Token::Zone(z, tab, within) => (z, tab, within),
                    Token::Tab(tab, within) => match stops.next().as_ref().map(|s| s.0.as_str()) {
                        Some("center") => (1, tab, within),
                        Some("right" | "end") => (2, tab, within),
                        _ => (0, tab, within),
                    },
                    Token::Piece(mut o) => {
                        let list = match zone {
                            0 => &mut line.left,
                            1 => &mut line.middle,
                            _ => &mut line.right,
                        };
                        let tabs = "\t".repeat(held.len());
                        letters += held.len() + o.piece.text.chars().count();
                        frame.gaps[zone].push_str(&std::mem::take(&mut ways));
                        // One in front of a control stays there. In it, the next words would take its place.
                        let outside = places.iter().any(|w| *w != o.within);
                        if !held.is_empty() && (o.piece.field.is_some() || outside) {
                            list.push(Piece {
                                text: tabs,
                                ..Default::default()
                            });
                        } else if !held.is_empty() {
                            o.piece.text.insert_str(0, &tabs);
                            o.split = true;
                        }
                        held.clear();
                        places.clear();
                        list.push(o.piece.clone());
                        if let Some(at) = o.piece.origin {
                            out.origins.insert(at, *o);
                        }
                        continue;
                    }
                };
                if to > zone {
                    zone = to;
                    ways.push_str(&held.concat::<str>());
                    ways.push_str(&tab);
                    held.clear();
                    places.clear();
                } else {
                    held.push(tab);
                    places.push(within);
                }
            }
            frame.tail = ways + &held.concat::<str>();
            let own = |n: &Node<'_, '_>| {
                let mut around = n.ancestors().skip(1);
                around.find(|a| !matches!(a.tag_name().name(), "sdt" | "sdtContent")) == Some(*p)
            };
            for n in p.descendants().filter(own) {
                match n.tag_name().name() {
                    "bookmarkStart" => frame.marks[0].push_str(&raw[n.range()]),
                    "bookmarkEnd" => frame.marks[1].push_str(&raw[n.range()]),
                    _ => {}
                }
            }
            frame.marks[1].push_str(&r.empty);
            out.edge.lines.push(line);
            out.lines.push(p.range());
            out.frames.push(frame);
        }
        let loose = |n: &Node<'_, '_>| {
            matches!(n.tag_name().name(), "bookmarkStart" | "bookmarkEnd")
                && !n.ancestors().any(|a| a.has_tag_name((W, "p")))
        };
        for n in root.descendants().filter(loose) {
            let next = out.lines.iter().position(|l| l.start > n.range().start);
            let place = match next {
                Some(i) => &mut out.frames[i].before,
                None => &mut out.after,
            };
            place.push_str(&raw[n.range()]);
        }
        if letters > LETTERS {
            return Some(kept());
        }
        let (at, side) = if kind == "header" {
            (found.last(), "bottom")
        } else {
            (found.first(), "top")
        };
        out.edge.rule = at
            .and_then(|p| kid(kid(kid(*p, "pPr")?, "pBdr")?, side))
            .is_some_and(|b| !matches!(b.attribute((W, "val")), Some("nil" | "none") | None));
        // A paragraph that is there only because Word wants one is no line.
        if out.edge.lines.len() == 1 && out.edge.lines[0] == Line::default() {
            out.edge.lines.clear();
        }
        Some(out)
    }
    pub(super) fn read(&self, section: Node<'_, '_>, kind: &str) -> Edges {
        let mut all = Edges::default();
        for n in section
            .children()
            .filter(|n| n.has_tag_name((W, format!("{kind}Reference").as_str())))
        {
            let source = n.attribute((REL, "id")).and_then(|id| self.sources.get(id));
            *all.named(n.attribute((W, "type")).unwrap_or("default")) = source.map(|s| s.edge.clone());
        }
        all
    }
    /// A part that several sections use must not change for all of them when one changes.
    /// Sections in a place that is not read here, such as a cover page in a box, use it as well.
    pub(super) fn count<'a>(
        &mut self,
        papers: impl Iterator<Item = &'a super::page::Paper>,
        body: Node<'_, '_>,
        sections: &[Node<'_, '_>],
    ) {
        for n in body.descendants() {
            let name = n.tag_name().name();
            if matches!(name, "headerReference" | "footerReference")
                && !n.parent().is_some_and(|s| sections.contains(&s))
            {
                if let Some(id) = n.attribute((REL, "id")) {
                    *self.uses.entry(id.to_owned()).or_default() += 1;
                }
            }
        }
        for p in papers {
            for (_, e) in p.headers.all().into_iter().chain(p.footers.all()) {
                if let Some(id) = e.as_ref().and_then(|e| e.part.as_ref()) {
                    *self.uses.entry(id.clone()).or_default() += 1;
                }
            }
        }
    }
    /// The parts that a section names, each for its kind of page.
    pub(super) fn write(
        &mut self,
        kind: &str,
        edges: &Edges,
        paper: &super::page::Paper,
        moved: bool,
    ) -> Result<Vec<(&'static str, String)>> {
        let mut out = vec![];
        for (which, edge) in edges.all() {
            let Some(edge) = edge else { continue };
            let source = edge
                .part
                .as_ref()
                .map(|id| self.sources.get(id).ok_or_else(bad))
                .transpose()?;
            let shifts = moved && edge.lines.iter().any(Line::stops);
            let id = match (source, &edge.part) {
                (Some(s), Some(id)) if s.edge == *edge && !shifts => id.clone(),
                _ => {
                    self.next += 1;
                    let mut new = vec![];
                    let data = self.render(kind, edge, source, (paper.room(), moved), &mut new)?;
                    let own = edge.part.as_ref().filter(|id| self.uses.get(*id) == Some(&1));
                    match (source, own) {
                        (Some(s), Some(id)) if !s.path.is_empty() => {
                            self.pictures.extend(new.into_iter().map(|n| (s.path.clone(), n)));
                            self.written.push((s.path.clone(), data, None));
                            id.clone()
                        }
                        _ => {
                            let from = source.map(|s| relations(&s.path));
                            self.part(kind, data, from, new)
                        }
                    }
                }
            };
            out.push((which, id));
        }
        Ok(out)
    }
    fn part(&mut self, kind: &str, data: String, from: Option<String>, new: Vec<New>) -> String {
        let mut n = 1;
        let free = |me: &Self, n: usize| {
            !me.taken.contains(&format!("word/{kind}{n}.xml"))
                && !me.relations.contains(&format!("\"rPaper{kind}{n}\""))
        };
        while !free(self, n) {
            n += 1;
        }
        let (path, id) = (format!("word/{kind}{n}.xml"), format!("rPaper{kind}{n}"));
        self.taken.insert(path.clone());
        self.links.push_str(&format!(
            r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{kind}{n}.xml"/>"#
        ));
        self.types.push_str(&format!(
            r#"<Override PartName="/{path}" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml"/>"#
        ));
        self.pictures.extend(new.into_iter().map(|n| (path.clone(), n)));
        self.written.push((path, data, from));
        id
    }
    fn render(
        &self,
        kind: &str,
        edge: &Edge,
        source: Option<&Source>,
        (room, moved): (i32, bool),
        new: &mut Vec<New>,
    ) -> Result<String> {
        if edge
            .watermark
            .as_ref()
            .is_some_and(|w| w.trim().is_empty() || w.chars().count() > 60 || w.chars().any(char::is_control))
        {
            return Err(bad());
        }
        let empty = Source::default();
        let old = source.unwrap_or(&empty);
        let same = edge.watermark == old.edge.watermark;
        let mark = match (&edge.watermark, &old.mark) {
            (Some(_), Some((_, range))) if same => old.raw[range.clone()].to_owned(),
            (Some(text), _) => watermark(text, self.next, room),
            (None, _) => String::new(),
        };
        if edge.kept {
            let known = Edge {
                watermark: old.edge.watermark.clone(),
                ..edge.clone()
            };
            if known != old.edge || old.raw.is_empty() {
                return Err(bad());
            }
            let result = match &old.mark {
                Some((_, r)) => format!("{}{mark}{}", &old.raw[..r.start], &old.raw[r.end..]),
                None => {
                    let doc = tree(&old.raw)?;
                    let root = doc.root_element();
                    let at = root
                        .first_element_child()
                        .map_or_else(|| old.raw.rfind("</"), |n| Some(n.range().start))
                        .ok_or_else(bad)?;
                    format!("{}<w:p>{mark}</w:p>{}", &old.raw[..at], &old.raw[at..])
                }
            };
            tree(&result)?;
            return Ok(result);
        }
        let letters = |l: &Line| -> usize { l.zones().into_iter().flatten().map(|p| p.text.chars().count()).sum() };
        if edge.lines.len() > LINES || edge.lines.iter().map(letters).sum::<usize>() > LETTERS {
            return Err(super::FfError::invalid(
                "This header or footer is too long. Use fewer words.",
            ));
        }
        let doc = if old.raw.is_empty() {
            None
        } else {
            Some(tree(&old.raw)?)
        };
        let node = |at: usize, tag: &str| {
            let d = doc.as_ref()?;
            d.descendants()
                .find(|n| n.range().start == at && n.has_tag_name((W, tag)))
        };
        let blank = [Line::default()];
        let lines = if edge.lines.is_empty() { &blank[..] } else { &edge.lines };
        let old_lines = if old.edge.lines.is_empty() && !old.lines.is_empty() {
            &blank[..]
        } else {
            &old.edge.lines
        };
        let known = if old.edge.kept { &[][..] } else { &old.lines[..] };
        let claims = claims(lines, old_lines, known.len());
        // The line between it and the text is at the edge that is next to the text.
        let (at, old_at, edge_side) = if kind == "header" {
            (lines.len() - 1, known.len().checked_sub(1), "bottom")
        } else {
            (0, (!known.is_empty()).then_some(0), "top")
        };
        let props_of = |i: usize| {
            known
                .get(i)
                .and_then(|r| node(r.start, "p"))
                .and_then(|p| kid(p, "pPr"))
        };
        let ruled = edge.rule != old.edge.rule || edge.rule && claims[at] != old_at;
        let border = match old_at.and_then(props_of).and_then(|p| kid(p, "pBdr")) {
            Some(b) if old.edge.rule => old.raw[b.range()].to_owned(),
            _ => {
                format!("<w:pBdr><w:{edge_side} w:val=\"single\" w:sz=\"6\" w:space=\"4\" w:color=\"auto\"/></w:pBdr>")
            }
        };
        let first = old.mark.as_ref().map(|m| Some(m.0));
        let holder = first
            .and_then(|m| claims.iter().position(|c| *c == m))
            .unwrap_or_else(|| old.mark.as_ref().map_or(0, |m| m.0).min(lines.len() - 1));
        let mut wraps = Wraps::new(old, doc.as_ref(), lines, &claims);
        let mut body = String::new();
        let mut near = known.len().checked_sub(1);
        for (i, line) in lines.iter().enumerate() {
            let claim = claims[i];
            let own = claim.is_none() || ruled && (i == at || claim == old_at);
            let frame = claim.and_then(|c| old.frames.get(c)).cloned().unwrap_or_default();
            wraps.go(0, old.around(&claims, i), &mut body);
            body.push_str(&frame.before);
            let was = claim.and_then(|c| old_lines.get(c));
            let shifts = moved && line.stops();
            if let Some(c) = claim {
                near = claim;
                if was == Some(line) && !own && !shifts && (same || i != holder) {
                    body.push_str(&old.raw[known[c].clone()]);
                    continue;
                }
            }
            let props = near.and_then(props_of);
            let mut changes: Vec<(&str, String)> = vec![];
            let zones = line.zones();
            // Words that change inside of their part leave its place alone, however the file made it.
            let steady = !shifts && was.is_some_and(|w| places(w) == places(line));
            let mut gaps = frame.gaps;
            if !steady {
                gaps = self.place(line, props, room, &mut changes);
            }
            if own {
                let line = if edge.rule && i == at { &border } else { "" };
                changes.push(("pBdr", line.to_owned()));
            }
            body.push_str("<w:p>");
            body.push_str(&format::rewrite(&old.raw, props, "pPr", changes));
            body.push_str(&frame.marks[0]);
            if i == holder {
                body.push_str(&mark);
            }
            let floor = wraps.open.len();
            // What stands in the line, with the controls it came from.
            let mut items: Vec<(Option<&[usize]>, String)> = vec![];
            for (z, pieces) in zones.iter().enumerate() {
                items.push((None, std::mem::take(&mut gaps[z])));
                for p in *pieces {
                    let was = p.origin.map(|at| old.origins.get(&at).ok_or_else(bad)).transpose()?;
                    let within = was.map(|o| o.within.as_slice());
                    if let Some(o) = was.filter(|o| {
                        !o.split && (o.piece == *p || p.field.as_deref() == Some("kept") && o.piece.field == p.field)
                    }) {
                        items.push((within, old.raw[o.range.clone()].to_owned()));
                        continue;
                    }
                    if p.link.is_some() || p.footnote.is_some() {
                        return Err(bad());
                    }
                    if p.text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
                        return Err(bad());
                    }
                    if let Some(picture) = p.picture.as_ref().filter(|_| p.field.as_deref() == Some("picture")) {
                        let free = |id: &usize| {
                            !self.taken.contains(&format!("word/{}", New::target(*id)))
                                && !self.names.contains(&New::name(*id))
                                && !self
                                    .pictures
                                    .iter()
                                    .map(|p| &p.1)
                                    .chain(new.iter())
                                    .any(|n| n.id == *id)
                        };
                        let id = (1..).find(free).ok_or_else(bad)?;
                        // A number that no picture of the text has.
                        let (run, clean) = picture::drawn(picture, 900_000 + id as u64, &New::name(id), TALL)?;
                        items.push((within, run));
                        new.push(New { id, clean });
                        continue;
                    }
                    let donor = was.and_then(|o| o.donor).and_then(|at| node(at, "r"));
                    let scratch = Block {
                        format: p.format.clone(),
                        text: p.text.clone(),
                        ..Default::default()
                    };
                    let turns = format::turns(&scratch, donor);
                    let (_, look) = format::properties(&scratch, donor, &old.raw, None, turns)?;
                    let r = run(&p.text, &look, false);
                    match &p.field {
                        Some(name) => {
                            let code = code(name).ok_or_else(bad)?;
                            let own = was.filter(|o| o.piece.field == p.field).and_then(|o| o.code.clone());
                            let open = own.unwrap_or_else(|| format!("<w:fldSimple w:instr=\" {} \">", x(code)));
                            items.push((within, format!("{open}{r}</w:fldSimple>")));
                        }
                        None => items.push((within, r)),
                    }
                }
            }
            for (n, (within, xml)) in items.iter().enumerate().filter(|(_, i)| !i.1.is_empty()) {
                let within = within.unwrap_or_else(|| {
                    let next = items[n + 1..].iter().find_map(|i| i.0);
                    shared(items[..n].iter().rev().find_map(|i| i.0), next)
                });
                wraps.go(floor, within, &mut body);
                body.push_str(xml);
            }
            wraps.go(floor, &[], &mut body);
            if steady {
                body.push_str(&frame.tail);
            }
            body.push_str(&frame.marks[1]);
            body.push_str("</w:p>");
        }
        wraps.go(0, &[], &mut body);
        // Places in the text that began or ended beside a line that is gone.
        for (_, f) in old
            .frames
            .iter()
            .enumerate()
            .filter(|(n, _)| !claims.contains(&Some(*n)))
        {
            body.push_str(&f.before);
        }
        body.push_str(&old.after);
        let tag = if kind == "header" { "hdr" } else { "ftr" };
        let result = match &doc {
            Some(d) if !old.edge.kept => {
                let start = d.root_element().range().start;
                let open = old.raw[start..].find('>').ok_or_else(bad)? + start;
                let head = old.raw[..open].trim_end_matches('/');
                let name = head[start + 1..].split(char::is_whitespace).next().ok_or_else(bad)?;
                format!("{head}>{body}</{name}>")
            }
            _ => format!(r#"{HEAD}<w:{tag} xmlns:w="{W}">{body}</w:{tag}>"#),
        };
        tree(&result)?;
        Ok(result)
    }
    /// Sets the stops for a line whose parts came, went or moved. Gives the tabs before each part.
    fn place(
        &self,
        line: &Line,
        props: Option<Node<'_, '_>>,
        room: i32,
        changes: &mut Vec<(&'static str, String)>,
    ) -> [String; 3] {
        const TAB: &str = "<w:r><w:tab/></w:r>";
        let (style, all) = self.stops(props);
        let several = line.stops();
        // Words that stand at a stop of their own stay there. The other parts come behind them.
        let count = places(line).1[0];
        let mut wanted: Vec<(i32, String)> = all
            .into_iter()
            .filter(|s| !matches!(s.0.as_str(), "center" | "right" | "end"))
            .take(count)
            .map(|s| (s.1, s.0))
            .collect();
        while wanted.len() < count {
            let last = wanted.last().map_or(0, |s| s.0);
            wanted.push((last + 1440, "left".into()));
        }
        let last = wanted.last().map_or(0, |s| s.0);
        let mut gaps = <[String; 3]>::default();
        if several {
            let end = room.max(last + 1);
            let middle = if last < room / 2 { room / 2 } else { (last + end) / 2 };
            for (z, at, kind) in [(1, middle, "center"), (2, end, "right")] {
                // Without words before it, both stops are always there, as in the headers of Word.
                if count == 0 || !line.zones()[z].is_empty() {
                    wanted.push((at, kind.into()));
                }
            }
            for (z, gap) in gaps.iter_mut().enumerate().skip(1) {
                if !line.zones()[z].is_empty() {
                    *gap = TAB.repeat(if count == 0 && z == 2 && line.middle.is_empty() {
                        2
                    } else {
                        1
                    });
                }
            }
        }
        let tabs = if wanted.is_empty() {
            String::new()
        } else {
            let gone: Vec<i32> = style
                .iter()
                .map(|s| s.1)
                .filter(|at| wanted.iter().all(|w| w.0 != *at))
                .collect();
            wanted.extend(gone.into_iter().map(|at| (at, "clear".into())));
            wanted.sort();
            let one = |(at, kind): &(i32, String)| format!("<w:tab w:val=\"{}\" w:pos=\"{at}\"/>", x(kind));
            format!("<w:tabs>{}</w:tabs>", wanted.iter().map(one).collect::<String>())
        };
        changes.push(("tabs", tabs));
        let side = match () {
            () if several || !line.left.is_empty() => "",
            () if !line.middle.is_empty() => "center",
            () if !line.right.is_empty() => "right",
            () => "",
        };
        let side = if side.is_empty() {
            String::new()
        } else {
            format!("<w:jc w:val=\"{side}\"/>")
        };
        changes.push(("jc", side));
        gaps
    }
    /// Writes the parts and takes away those that no section uses any more, with the pictures only they had.
    /// Says whether anything has changed.
    pub(super) fn finish(self, parts: &mut Parts, main: &str) -> Result<bool> {
        let mut changed = !self.written.is_empty();
        if !self.links.is_empty() {
            if !has(parts, RELS) {
                set(parts, RELS, rels(&[]));
            }
            append(parts, RELS, "Relationships", &self.links)?;
            append(parts, TYPES, "Types", &self.types)?;
        }
        for (path, data, from) in self.written {
            let beside = relations(&path);
            // A picture that was taken out must not stay in the file.
            let mut gone = vec![];
            if let Some(from) = from.filter(|f| has(parts, f)) {
                let copy = xml(parts, &from)?.to_owned();
                gone = unnamed(&copy, "", &data)?;
                set(parts, &beside, copy);
            } else if has(parts, &beside) && has(parts, &path) {
                gone = unnamed(xml(parts, &beside)?, xml(parts, &path)?, &data)?;
            }
            for (id, _) in &gone {
                without(parts, &beside, |n| n.attribute("Id") == Some(id))?;
            }
            set(parts, &path, data);
            for (_, target) in gone {
                unused(parts, &target)?;
            }
        }
        for (path, New { id, clean }) in self.pictures {
            picture::keep(parts, &relations(&path), &New::name(id), &New::target(id), clean)?;
        }
        let doc = tree(main)?;
        let used: HashSet<&str> = doc
            .descendants()
            .filter(|n| matches!(n.tag_name().name(), "headerReference" | "footerReference"))
            .filter_map(|n| n.attribute((REL, "id")))
            .collect();
        let mut gone: Vec<(&str, &str)> = self
            .sources
            .iter()
            .filter(|(id, s)| !used.contains(id.as_str()) && !s.path.is_empty())
            .map(|(id, s)| (id.as_str(), s.path.as_str()))
            .collect();
        gone.sort_unstable();
        changed |= !gone.is_empty();
        for (id, path) in gone {
            without(parts, RELS, |n| n.attribute("Id") == Some(id))?;
            let short = path.trim_start_matches("word/");
            if xml(parts, RELS)?.contains(&format!("\"{short}\"")) {
                continue;
            }
            let beside = relations(path);
            let media: Vec<String> = match has(parts, &beside) {
                true => tree(xml(parts, &beside)?)?
                    .root_element()
                    .children()
                    .filter(|n| n.attribute("TargetMode").is_none())
                    .filter_map(|n| n.attribute("Target"))
                    .filter(|t| t.starts_with("media/"))
                    .map(str::to_owned)
                    .collect(),
                false => vec![],
            };
            parts.retain(|p| p.0 != path && p.0 != beside);
            without(parts, TYPES, |n| n.attribute("PartName") == Some(&format!("/{path}")))?;
            for m in media {
                unused(parts, &m)?;
            }
        }
        Ok(changed)
    }
}
/// Which parts of a line have words, and how many tabs are among them. As long as this stays, the stops fit.
fn places(line: &Line) -> ([bool; 3], [usize; 3]) {
    let tabs = |z: &Vec<Piece>| z.iter().map(|p| p.text.matches('\t').count()).sum();
    (line.zones().map(|z| !z.is_empty()), line.zones().map(tabs))
}
/// The line of the file that each line was: the one its words come from, or else the one at the same place.
fn claims(lines: &[Line], old: &[Line], known: usize) -> Vec<Option<usize>> {
    let origin = |l: &Line| l.zones().into_iter().flatten().find_map(|p| p.origin);
    let mut taken = vec![false; known];
    let mut found: Vec<Option<usize>> = lines
        .iter()
        .map(|l| {
            let at = origin(l)?;
            let has = |o: &Line| o.zones().into_iter().flatten().any(|p| p.origin == Some(at));
            let i = old.iter().take(known).position(has).filter(|i| !taken[*i])?;
            taken[i] = true;
            Some(i)
        })
        .collect();
    let alike = lines.len() == known;
    for (i, claim) in found.iter_mut().enumerate() {
        let blank = |l: &Line| l.zones().iter().all(|z| z.is_empty());
        if claim.is_none() && i < known && !taken[i] && (alike || blank(&lines[i]) == blank(&old[i])) {
            taken[i] = true;
            *claim = Some(i);
        }
    }
    found
}
/// Pictures that a part named before and does not name any more, each with its place.
fn unnamed(relations: &str, before: &str, now: &str) -> Result<Vec<(String, String)>> {
    let doc = tree(relations)?;
    let all = doc
        .root_element()
        .children()
        .filter(|n| n.attribute("TargetMode").is_none());
    Ok(all
        .filter_map(|n| Some((n.attribute("Id")?, n.attribute("Target")?)))
        .filter(|(id, target)| {
            let named = |src: &str| src.contains(&format!("\"{id}\"")) || src.contains(&format!("'{id}'"));
            target.starts_with("media/") && !named(now) && (before.is_empty() || named(before))
        })
        .map(|(id, target)| (id.to_owned(), target.to_owned()))
        .collect())
}
/// Takes a picture out of the file when nothing names it any more.
fn unused(parts: &mut Parts, target: &str) -> Result<()> {
    let shared = parts
        .iter()
        .any(|p| p.0.ends_with(".rels") && String::from_utf8_lossy(&p.1).contains(target));
    if !shared {
        parts.retain(|p| p.0 != format!("word/{target}"));
        without(parts, TYPES, |n| {
            n.attribute("PartName") == Some(&format!("/word/{target}"))
        })?;
    }
    Ok(())
}
fn relations(path: &str) -> String {
    format!("word/_rels/{}.rels", path.trim_start_matches("word/"))
}
fn without(parts: &mut Parts, name: &str, gone: impl Fn(Node<'_, '_>) -> bool) -> Result<()> {
    let raw = xml(parts, name)?;
    let range = tree(raw)?
        .root_element()
        .children()
        .find(|n| n.is_element() && gone(*n))
        .map(|n| n.range());
    if let Some(r) = range {
        let result = format!("{}{}", &raw[..r.start], &raw[r.end..]);
        set(parts, name, result);
    }
    Ok(())
}
/// Large grey letters across the page, in the way Word writes and finds them.
fn watermark(text: &str, n: usize, room: i32) -> String {
    let count = text.chars().count().max(1) as f64;
    let wide = (f64::from(room) / 20.0).clamp(120.0, 900.0);
    let tall = (wide / (count * 0.55)).min(wide * 0.3);
    let wide = (tall * count * 0.55).min(wide);
    format!(
        r##"<w:r><w:pict xmlns:v="{V}" xmlns:o="urn:schemas-microsoft-com:office:office"><v:shapetype id="_x0000_t136" coordsize="21600,21600" o:spt="136" adj="10800" path="m@7,l@8,m@5,21600l@6,21600e"><v:formulas><v:f eqn="sum #0 0 10800"/><v:f eqn="prod #0 2 1"/><v:f eqn="sum 21600 0 @1"/><v:f eqn="sum 0 0 @2"/><v:f eqn="sum 21600 0 @3"/><v:f eqn="if @0 @3 0"/><v:f eqn="if @0 21600 @1"/><v:f eqn="if @0 0 @2"/><v:f eqn="if @0 @4 21600"/></v:formulas><v:path textpathok="t" o:connecttype="custom" o:connectlocs="@9,0;@10,10800;@11,21600;@12,10800" o:connectangles="270,180,90,0"/><v:textpath on="t" fitshape="t"/></v:shapetype><v:shape id="PowerPlusWaterMarkObject{n}" type="#_x0000_t136" style="position:absolute;margin-left:0;margin-top:0;width:{wide:.1}pt;height:{tall:.1}pt;rotation:315;z-index:-251658752;mso-position-horizontal:center;mso-position-horizontal-relative:margin;mso-position-vertical:center;mso-position-vertical-relative:margin" o:allowincell="f" fillcolor="silver" stroked="f"><v:fill opacity=".5"/><v:textpath style="font-family:&quot;Calibri&quot;;font-size:1pt" string="{}"/></v:shape></w:pict></w:r>"##,
        x(text)
    )
}
