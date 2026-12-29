//! Pictures that lie on a sheet. A picture from another program keeps everything that is not asked to change. What is
//! linked to another file, in a group or of an unknown form is only listed and never written.
use super::{
    attach,
    figure::{drawing, A, D, EMU, LAST, TYPES},
    metadata::{add_item, part, remove_item},
    structure::Change,
    *,
};
use crate::builtin::pack::Rels;
use crate::ooxml::REL;

/// How many pictures of a sheet are listed. The others stay in the file.
pub const MOST: usize = 200;
/// The longest description, in characters.
pub const WORDS: usize = 1000;
/// The bytes of new pictures, by the name that was made from them.
pub type Media = HashMap<String, std::sync::Arc<Vec<u8>>>;

/// What happens to a picture when the cells under it move or change their size.
#[derive(Deserialize, serde::Serialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub enum How {
    /// It moves and gets another size with its cells.
    #[default]
    Both,
    /// It moves with its cells and keeps its size.
    Move,
    Stay,
    /// It counts from the corner of the sheet, not from a cell.
    Sheet,
}
/// Where a picture lies. Corners are a row and a column, counted from 1, and how far down and across from there, in the
/// units of drawings. Without a second corner the picture has a size of its own.
#[derive(Deserialize, serde::Serialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub from: [i64; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<[i64; 4]>,
    /// Across and down. Beside a second corner it only says how large the picture was when it was placed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[i64; 2]>,
    #[serde(default)]
    pub how: How,
}
const FAR: i64 = 1 << 40;
impl Frame {
    pub fn check(&self) -> Result<()> {
        let corner = |[r, c, y, x]: [i64; 4]| {
            (1..=1_048_576).contains(&r) && (1..=16_384).contains(&c) && [y, x].iter().all(|n| n.abs() <= FAR)
        };
        let known = corner(self.from)
            && self.to.is_none_or(corner)
            && self.size.is_none_or(|s| s.iter().all(|n| (0..=FAR).contains(n)))
            && (self.to.is_some() || self.size.is_some());
        known.then_some(()).ok_or_else(invalid)
    }
    /// Lets the picture follow a row or column. One that is deleted takes its part of the picture along, and a picture
    /// that lies on nothing else stays on what takes its place.
    pub(super) fn follow(&mut self, change: Change) -> Result<()> {
        if matches!(self.how, How::Stay | How::Sheet) {
            return Ok(());
        }
        let (line, far) = if change.row { (0, 2) } else { (1, 3) };
        let old = self.from[line];
        let at = |n: i64| usize::try_from(n).map_err(|_| unsupported());
        let next = change.remap(at(old)?)?.map(|n| n as i64);
        let last = if change.row { 1_048_576 } else { 16_384 };
        self.from[line] = next.unwrap_or(old);
        let Some(to) = &mut self.to else { return Ok(()) };
        let end = to[line];
        // A line that is carried elsewhere takes the whole picture along, and does not pull it apart.
        if self.how == How::Move || change.to.is_some() || end <= old {
            to[line] = (self.from[line] + (end - old)).clamp(1, last);
            return Ok(());
        }
        if next.is_none() {
            self.from[far] = 0;
        }
        match change.remap(at(end)?)? {
            Some(n) => to[line] = n as i64,
            None => to[far] = 0,
        }
        Ok(())
    }
}

fn whole(node: El, name: &str) -> Option<i64> {
    node.kid(name)?.words().trim().parse().ok()
}
fn corner(node: El) -> Option<[i64; 4]> {
    Some([
        whole(node, "row")?.checked_add(1)?,
        whole(node, "col")?.checked_add(1)?,
        whole(node, "rowOff").unwrap_or(0),
        whole(node, "colOff").unwrap_or(0),
    ])
}
/// Where an anchor of a drawing puts what is in it.
fn frame(anchor: El) -> Option<Frame> {
    let size = |e: El| Some([e.at("cx")?.trim().parse().ok()?, e.at("cy")?.trim().parse().ok()?]);
    let frame = match anchor.tag_name().name() {
        "twoCellAnchor" => Frame {
            from: corner(anchor.kid("from")?)?,
            to: Some(corner(anchor.kid("to")?)?),
            size: None,
            how: match anchor.at("editAs") {
                Some("oneCell") => How::Move,
                Some("absolute") => How::Stay,
                _ => How::Both,
            },
        },
        "oneCellAnchor" => Frame {
            from: corner(anchor.kid("from")?)?,
            to: None,
            size: Some(size(anchor.kid("ext")?)?),
            how: How::Move,
        },
        "absoluteAnchor" => {
            let pos = anchor.kid("pos")?;
            let n = |k| pos.at(k)?.trim().parse::<i64>().ok();
            Frame {
                from: [1, 1, n("y")?, n("x")?],
                to: None,
                size: Some(size(anchor.kid("ext")?)?),
                how: How::Sheet,
            }
        }
        _ => return None,
    };
    frame.check().ok()?;
    Some(frame)
}
fn properties<'a, 'i>(pic: El<'a, 'i>) -> Option<El<'a, 'i>> {
    pic.kid("nvPicPr")?.kid("cNvPr")
}
/// What is shown of a picture that is not put into its place as it is.
fn drawn(pic: El, entry: &mut Value) {
    let part = |n: El, k: &str| n.at(k).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.) / 100_000.;
    if let Some(cut) = pic.kid("blipFill").and_then(|b| b.kid("srcRect")) {
        let cut = ["l", "t", "r", "b"].map(|k| part(cut, k).clamp(0., 1.));
        if cut.iter().any(|n| *n > 0.) && cut[0] + cut[2] < 1. && cut[1] + cut[3] < 1. {
            entry["cut"] = json!(cut);
        }
    }
    if let Some(form) = pic.kid("spPr").and_then(|s| s.kid("xfrm")) {
        let turn = form.at("rot").and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.) / 60_000.;
        if turn.is_finite() && turn % 360. != 0. {
            entry["turn"] = json!(turn.rem_euclid(360.));
        }
        let flip = ["flipH", "flipV"].map(|k| form.at(k).is_some_and(crate::builtin::pack::on));
        if flip != [false; 2] {
            entry["flip"] = json!(flip);
        }
    }
}
/// The kinds that a web view and the readers of this program know. Others are named and not drawn.
fn showable(target: &str) -> bool {
    let end = target.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    [
        "png", "jpg", "jpeg", "jpe", "jfif", "gif", "bmp", "dib", "tif", "tiff", "webp",
    ]
    .contains(&end.as_str())
}
/// The pictures of a drawing, written like the steps that change them, and how many more there are.
pub(crate) fn pictures_of(drawing: &str, rels: &Rels) -> (Vec<Value>, usize) {
    let Ok(doc) = tree(drawing) else { return (vec![], 0) };
    let mut numbers: HashMap<&str, usize> = HashMap::new();
    for n in doc.descendants().filter(|n| n.is("cNvPr")) {
        *numbers.entry(n.at("id").unwrap_or("")).or_default() += 1;
    }
    let mut out: Vec<Value> = Vec::new();
    let mut more = 0;
    for anchor in doc.root_element().children().filter(|n| n.is_element()) {
        let Some(frame) = frame(anchor) else { continue };
        let single = anchor.kid("pic");
        let grouped = || anchor.kid("grpSp")?.descendants().find(|n| n.is("pic"));
        let Some(pic) = single.or_else(grouped) else { continue };
        if out.len() == MOST {
            more += 1;
            continue;
        }
        let named = match anchor.kid("grpSp") {
            Some(group) => group.kid("nvGrpSpPr").and_then(|n| n.kid("cNvPr")),
            None => properties(pic),
        };
        let said = |n: Option<El>| {
            let text = ["descr", "title"]
                .iter()
                .find_map(|k| n?.at(k).filter(|t| !t.trim().is_empty()));
            text.map(|t| t.chars().take(WORDS).collect::<String>())
        };
        let text = said(named).or_else(|| said(properties(pic))).unwrap_or_default();
        let number = named.and_then(|n| n.at("id")).unwrap_or("");
        let id = number.parse::<u64>().ok().filter(|n| *n <= LAST);
        let blip = pic.kid("blipFill").and_then(|b| b.kid("blip"));
        let inside = blip
            .and_then(|b| rels.get(b.rel("embed")?))
            .filter(|r| r.kind == "image" && !r.outside);
        // A picture that is kept in another file is never fetched, also when a copy of it is here.
        let linked = blip.is_none_or(|b| b.rel("link").is_some());
        let state = match inside {
            _ if single.is_none() => "group",
            None => "linked",
            Some(rel) if showable(&rel.target) => "shown",
            Some(_) => "other",
        };
        let own = single.is_some() && inside.is_some() && !linked && frame.how != How::Sheet;
        let mut entry = json!({"op":"picture","id":id,"place":frame,"text":text,"state":state,
            "editable":own && id.is_some() && numbers.get(number) == Some(&1)});
        if single.is_some() {
            drawn(pic, &mut entry);
        }
        if let Some(rel) = inside.filter(|_| state == "shown") {
            entry["part"] = json!(rel.target);
        }
        out.push(entry);
    }
    (out, more)
}

/// Moves a picture that is only a change, or one of the file that is shown, along with rows or columns.
pub(super) fn follow(step: &Value, change: Change) -> Result<Option<Value>> {
    let mut next = step.clone();
    if !step["place"].is_null() {
        let mut place: Frame = serde_json::from_value(step["place"].clone()).map_err(|_| invalid())?;
        place.follow(change)?;
        next["place"] = json!(place);
    }
    Ok(Some(next))
}
/// The number of a picture that a change is for.
fn numbered(anchor: El) -> Option<usize> {
    properties(anchor.kid("pic")?)?.at("id")?.parse().ok()
}
/// Text of a node, or a new node in its place when it is written as a single tag.
fn said(src: &str, node: El, text: &str) -> Result<(std::ops::Range<usize>, String)> {
    let raw = &src[node.range()];
    if raw.ends_with("/>") {
        let tag = raw[1..raw.len() - 2]
            .split_whitespace()
            .next()
            .ok_or_else(unsupported)?;
        return Ok((node.range(), format!("<{tag}>{text}</{tag}>")));
    }
    let start = raw.find('>').ok_or_else(unsupported)? + 1;
    let end = raw.rfind("</").ok_or_else(unsupported)?;
    Ok((node.range().start + start..node.range().start + end, text.to_owned()))
}
fn attribute(src: &str, node: El, name: &str, value: &str) -> (std::ops::Range<usize>, String) {
    let text = format!(r#"{name}="{}""#, x(value));
    if let Some(old) = node.attribute_node(name) {
        return (old.range(), text);
    }
    let raw = &src[node.range()];
    let tag = raw
        .find(|c: char| c.is_whitespace() || matches!(c, '>' | '/'))
        .unwrap_or(raw.len());
    let at = node.range().start + tag;
    (at..at, format!(" {text}"))
}
type Changes = Vec<(std::ops::Range<usize>, String)>;
fn moved(src: &str, node: El, [row, column, down, across]: [i64; 4], out: &mut Changes) -> Result<()> {
    for (name, value) in [
        ("row", row - 1),
        ("col", column - 1),
        ("rowOff", down),
        ("colOff", across),
    ] {
        let old = node.kid(name).ok_or_else(unsupported)?;
        if old.words().trim().parse() != Ok(value) {
            out.push(said(src, old, &value.to_string())?);
        }
    }
    Ok(())
}
/// Writes only what is different, so that everything else about the anchor stays as another program wrote it.
fn placed(src: &str, anchor: El, place: &Frame, out: &mut Changes) -> Result<()> {
    place.check()?;
    let old = frame(anchor).ok_or_else(unsupported)?;
    if old.how != place.how || old.to.is_some() != place.to.is_some() || place.how == How::Sheet {
        return Err(unsupported());
    }
    moved(src, anchor.kid("from").ok_or_else(unsupported)?, place.from, out)?;
    if let Some(to) = place.to {
        moved(src, anchor.kid("to").ok_or_else(unsupported)?, to, out)?;
    }
    let Some(size) = place.size.filter(|s| old.size != Some(*s)) else {
        return Ok(());
    };
    let inner = anchor.kid("pic").and_then(|p| p.kid("spPr")?.kid("xfrm")?.kid("ext"));
    let own = anchor.kid("ext").filter(|_| place.to.is_none());
    for node in own.into_iter().chain(inner) {
        for (name, value) in [("cx", size[0]), ("cy", size[1])] {
            out.push(attribute(src, node, name, &value.to_string()));
        }
    }
    Ok(())
}
/// Lets a picture of the file follow its rows or columns. Says whether this anchor has one.
pub(super) fn shifted(src: &str, anchor: El, change: Change, out: &mut Changes) -> Result<bool> {
    let Some(mut place) = anchor.kid("pic").and_then(|_| frame(anchor)) else {
        return Ok(false);
    };
    if place.how == How::Sheet {
        return Ok(true);
    }
    place.follow(change)?;
    place.size = None;
    moved(src, anchor.kid("from").ok_or_else(unsupported)?, place.from, out)?;
    if let Some(to) = place.to {
        moved(src, anchor.kid("to").ok_or_else(unsupported)?, to, out)?;
    }
    Ok(true)
}

/// A new picture, or what is different about one that is there.
pub(super) struct Wanted<'a> {
    pub place: Option<&'a Frame>,
    pub text: Option<&'a str>,
    pub gone: bool,
    pub source: Option<&'a str>,
}
pub(super) fn put(
    book: &mut Book,
    changed: &mut HashMap<String, String>,
    path: &str,
    id: usize,
    step: &Wanted,
) -> Result<Option<String>> {
    if id as u64 > LAST || step.text.is_some_and(|t| t.chars().count() > WORDS) {
        return Err(invalid());
    }
    if let (Some(source), false) = (step.source, step.gone) {
        let place = step.place.ok_or_else(invalid)?;
        add(book, changed, path, id, place, step.text.unwrap_or(""), source)?;
        return Ok(None);
    }
    let name = drawing(book, changed, path, false)?.ok_or_else(missing)?;
    let src = part(book, changed, &name)?;
    let doc = tree(&src)?;
    let mut found = doc
        .descendants()
        .filter(|n| n.is("cNvPr") && n.at("id").is_some_and(|v| v.parse() == Ok(id)));
    let (Some(_), None) = (found.next(), found.next()) else {
        return Err(unsupported());
    };
    let anchor = doc
        .root_element()
        .children()
        .find(|a| numbered(*a) == Some(id))
        .ok_or_else(unsupported)?;
    let pic = anchor.kid("pic").ok_or_else(unsupported)?;
    let blip = pic
        .kid("blipFill")
        .and_then(|b| b.kid("blip"))
        .ok_or_else(unsupported)?;
    if blip.rel("link").is_some() {
        return Err(unsupported());
    }
    if step.gone {
        let rid = blip.rel("embed").ok_or_else(unsupported)?.to_owned();
        let next = patch(&src, vec![(anchor.range(), String::new())])?;
        changed.insert(name.clone(), next);
        return release(book, changed, &name, &rid);
    }
    let mut changes = Vec::new();
    if let Some(place) = step.place {
        placed(&src, anchor, place, &mut changes)?;
    }
    if let Some(text) = step.text {
        let node = properties(pic).ok_or_else(unsupported)?;
        if node.at("descr").unwrap_or("") != text {
            changes.push(attribute(&src, node, "descr", text));
        }
    }
    let next = patch(&src, changes)?;
    changed.insert(name, next);
    Ok(None)
}
/// Gives back the file of a picture that is gone, unless something else in the workbook may use it.
fn release(book: &mut Book, changed: &mut HashMap<String, String>, name: &str, rid: &str) -> Result<Option<String>> {
    if part(book, changed, name)?.contains(&format!("\"{rid}\"")) {
        return Ok(None);
    }
    let (rels_path, rels) = attach::beside_sheet(book, changed, name)?;
    let target = {
        let doc = tree(&rels)?;
        let mut own = doc
            .root_element()
            .kids("Relationship")
            .filter(|r| r.at("Id") == Some(rid));
        let rel = own.next().ok_or_else(unsupported)?;
        attach::full(rel.at("Target").ok_or_else(unsupported)?)
    };
    changed.insert(rels_path, remove_item(&rels, "Id", rid)?);
    let Ok(target) = target else { return Ok(None) };
    let file = target.rsplit('/').next().unwrap_or("").to_lowercase();
    if !book.pack.has(&target) || !target.starts_with("xl/media/") || !book.pack.roomy() {
        return Ok(None);
    }
    let mut lists: Vec<String> = book.pack.names();
    lists.extend(changed.keys().map(|n| n.to_lowercase()));
    lists.retain(|n| n.ends_with(".rels"));
    lists.sort();
    lists.dedup();
    for list in lists {
        // The names of the package are known in small letters, those of the changes as they are written.
        let own = changed
            .iter()
            .find(|(n, _)| n.to_lowercase() == list)
            .map(|(_, t)| t.clone());
        let text = match own {
            Some(text) => text,
            None => read_text(book, &list)?,
        };
        if text.to_lowercase().contains(&file) {
            return Ok(None);
        }
    }
    let types = part(book, changed, TYPES)?;
    let own = format!("/{target}");
    let named = tree(&types)?
        .root_element()
        .kids("Override")
        .any(|o| o.at("PartName") == Some(&own));
    if named {
        changed.insert(TYPES.into(), remove_item(&types, "PartName", &own)?);
    }
    Ok(Some(target))
}
/// Adds the bytes of a picture once, however often it is used, and says to the package what they are.
fn kept(book: &mut Book, changed: &mut HashMap<String, String>, source: &str) -> Result<String> {
    if let Some((name, _)) = book.made.iter().find(|(_, from)| *from == source) {
        return Ok(name.clone());
    }
    let (end, kind) = match book.media.get(source).map(|b| b.as_slice()) {
        Some(b) if b.starts_with(b"\x89PNG") => ("png", "image/png"),
        Some([0xFF, 0xD8, ..]) => ("jpeg", "image/jpeg"),
        // Nothing is written from a trial, so the bytes are not needed for it.
        None if book.trial => ("png", "image/png"),
        _ => {
            return Err(FfError::invalid(
                "A picture of this sheet is no longer at hand. Insert it again.",
            ))
        }
    };
    let names = book.pack.names();
    let free = |n: &usize| {
        let start = format!("xl/media/image{n}.");
        !names.iter().any(|s| s.starts_with(&start)) && !book.made.keys().any(|s| s.starts_with(&start))
    };
    let n = (1..100_000).find(free).ok_or_else(large)?;
    let name = format!("xl/media/image{n}.{end}");
    let types = part(book, changed, TYPES)?;
    let known = {
        let doc = tree(&types)?;
        let mut list = doc.root_element().kids("Default");
        let own = list.find(|d| d.at("Extension").is_some_and(|e| e.eq_ignore_ascii_case(end)));
        own.map(|d| d.at("ContentType").is_some_and(|t| t.eq_ignore_ascii_case(kind)))
    };
    let item = match known {
        Some(true) => None,
        Some(false) => Some(format!(r#"<Override PartName="/{name}" ContentType="{kind}"/>"#)),
        None => Some(format!(r#"<Default Extension="{end}" ContentType="{kind}"/>"#)),
    };
    if let Some(item) = item {
        changed.insert(TYPES.into(), add_item(&types, &item)?);
    }
    book.made.insert(name.clone(), source.to_owned());
    Ok(name)
}
fn add(
    book: &mut Book,
    changed: &mut HashMap<String, String>,
    path: &str,
    id: usize,
    place: &Frame,
    text: &str,
    source: &str,
) -> Result<()> {
    place.check()?;
    let (Some(to), How::Both, true) = (place.to, place.how, id > 0) else {
        return Err(invalid());
    };
    let name = drawing(book, changed, path, true)?.ok_or_else(missing)?;
    let src = part(book, changed, &name)?;
    let doc = tree(&src)?;
    let root = doc.root_element();
    let taken = |n: El| n.is("cNvPr") && n.at("id").is_some_and(|v| v.parse() == Ok(id));
    if root.tag_name().namespace() != Some(D)
        || root.children().filter(|n| n.is_element()).count() >= 10_000
        || doc.descendants().any(taken)
    {
        return Err(unsupported());
    }
    let media = kept(book, changed, source)?;
    let (rels_path, rels) = attach::beside_sheet(book, changed, &name)?;
    let (rels, rid) = attach::relate(&rels, "image", &media.replacen("xl/", "../", 1), false)?;
    // Other programs name this space in a way of their own, or not at all.
    let space = match root.lookup_namespace_uri(Some("xdr")) == Some(D) {
        true => String::new(),
        false => format!(r#" xmlns:xdr="{D}""#),
    };
    let point = |tag: &str, [row, column, down, across]: [i64; 4]| {
        format!(
            "<xdr:{tag}><xdr:col>{}</xdr:col><xdr:colOff>{across}</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>{down}</xdr:rowOff></xdr:{tag}>",
            column - 1,
            row - 1
        )
    };
    let [cx, cy] = place.size.unwrap_or_default();
    let item = format!(
        r#"<xdr:twoCellAnchor{space} editAs="twoCell">{}{}<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="{id}" name="Picture {id}" descr="{}"/><xdr:cNvPicPr><a:picLocks xmlns:a="{A}" noChangeAspect="1"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip xmlns:a="{A}" xmlns:r="{REL}" r:embed="{rid}"/><a:stretch xmlns:a="{A}"><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm xmlns:a="{A}"><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom xmlns:a="{A}" prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic><xdr:clientData/></xdr:twoCellAnchor>"#,
        point("from", place.from),
        point("to", to),
        x(text)
    );
    let next = match src.rfind("</") {
        Some(end) if !src[root.range()].ends_with("/>") => patch(&src, vec![(end..end, item)])?,
        _ => return Err(unsupported()),
    };
    changed.insert(rels_path, rels);
    changed.insert(name, next);
    Ok(())
}
/// A distance on the screen in the units of drawings.
pub fn units(pixels: f64) -> i64 {
    (pixels * EMU).round() as i64
}
