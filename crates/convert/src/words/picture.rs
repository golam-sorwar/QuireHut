//! A requested PNG becomes a local image part. Never follow an external URI.
use super::{append, bad, format, large, rels, set, tree, x, xml, Node, Parts, Result, REL, RELS, TYPES, W};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// English units in a pixel.
const EMU: u64 = 9525;
const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
/// The most a picture can take of the height of a page, in English units.
const TALL: u64 = 9_500_000;
/// A setting of the file that has no name here. It stays until the person chooses another one.
const KEPT: &str = "kept";
/// A picture beside the words hangs on a paragraph of its own, which must not take a line.
const TIGHT: &str = r#"<w:spacing w:before="0" w:after="0" w:line="20" w:lineRule="exact"/>"#;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Picture {
    pub data: String,
    pub width: u32,
    pub description: String,
    /// How the words go around it: `square`, `topBottom`, `behind` or `front`. Without it the picture stands in the line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap: Option<String>,
    /// `left`, `center` or `right`, between the margins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    /// `top` or `bottom` of the text on the page. Without it the picture stays beside its paragraph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical: Option<String>,
    /// It is a picture of the file. Its bytes stay there, and `data` is only a small copy to look at.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub original: bool,
}
impl Picture {
    fn placed(&self) -> bool {
        let one = |v: &Option<String>, known: &[&str]| v.as_deref().is_none_or(|v| known.contains(&v));
        one(&self.wrap, &["square", "topBottom", "behind", "front"])
            && one(&self.align, &["left", "center", "right"])
            && one(&self.vertical, &["top", "bottom"])
            && (self.wrap.is_some() || self.vertical.is_none())
    }
}
/// The picture itself, written again so that nothing else travels with it, and its size.
fn checked(picture: &Picture) -> Result<(Vec<u8>, u32, u32)> {
    if picture.data.len() > 1_398_104 || picture.description.len() > 1024 || !(48..=600).contains(&picture.width) {
        return Err(large());
    }
    let bytes = STANDARD.decode(&picture.data).map_err(|_| bad())?;
    if bytes.len() > 1 << 20 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(bad());
    }
    let reader = image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png);
    let (width, height) = reader.into_dimensions().map_err(|_| bad())?;
    if width == 0 || height == 0 || width > 4096 || height > 4096 || width * height > 8_000_000 {
        return Err(large());
    }
    let image = still(&bytes)?;
    let (width, height) = image.size();
    let clean = crate::scene::png(image.image())?;
    if clean.len() > 4 << 20 {
        return Err(large());
    }
    Ok((clean, width, height))
}
/// A picture in a copy without pages. A web page can hold it, and the others say what it shows.
pub(super) fn text(out: &mut String, picture: &Picture, format: &str) -> Result<()> {
    let said = picture.description.trim();
    match format {
        "html" => {
            let (clean, ..) = checked(&Picture {
                width: picture.width.clamp(48, 600),
                description: String::new(),
                ..picture.clone()
            })?;
            out.push_str(&format!(
                "<p><img src=\"data:image/png;base64,{}\" width=\"{}\" alt=\"{}\"></p>\n",
                STANDARD.encode(clean),
                picture.width,
                x(said)
            ));
        }
        _ if said.is_empty() => out.push_str("(Picture)\n\n"),
        "md" => out.push_str(&format!(
            "(Picture: {})\n\n",
            super::plain_words(&said.replace('\n', " "))
        )),
        _ => out.push_str(&format!("(Picture: {said})\n\n")),
    }
    Ok(())
}
/// Everything that says where a picture stands, for one that hangs beside the words.
fn hanging(picture: &Picture) -> (String, String, &'static str, bool) {
    let across = format!(
        r#"<wp:positionH relativeFrom="margin"><wp:align>{}</wp:align></wp:positionH>"#,
        picture.align.as_deref().unwrap_or("left")
    );
    let down = match picture.vertical.as_deref() {
        Some(at) => format!(r#"<wp:positionV relativeFrom="margin"><wp:align>{at}</wp:align></wp:positionV>"#),
        None => r#"<wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV>"#.to_owned(),
    };
    let wrap = match picture.wrap.as_deref() {
        Some("square") => r#"<wp:wrapSquare wrapText="bothSides"/>"#,
        Some("topBottom") => "<wp:wrapTopAndBottom/>",
        _ => "<wp:wrapNone/>",
    };
    (across, down, wrap, picture.wrap.as_deref() == Some("behind"))
}
fn anchor(names: &str, id: u64, behind: bool, inside: &str) -> String {
    format!(
        r#"<wp:anchor{names} distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="{id}" behindDoc="{}" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/>{inside}</wp:anchor>"#,
        u8::from(behind)
    )
}
/// The run that shows a picture, and its clean bytes. `tall` is the most it can take of the page, in English units.
pub(super) fn drawn(picture: &Picture, id: u64, rid: &str, tall: u64) -> Result<(String, Vec<u8>)> {
    if !picture.placed() {
        return Err(bad());
    }
    let (clean, width, height) = checked(picture)?;
    let cx = u64::from(picture.width) * EMU;
    let cy = cx * u64::from(height) / u64::from(width);
    if cy > tall {
        return Err(super::FfError::invalid("Reduce the picture width to fit on a page."));
    }
    let desc = x(&picture.description);
    let names = format!(r#" xmlns:wp="{WP}" xmlns:a="{A}" xmlns:pic="{PIC}" xmlns:r="{REL}""#);
    let size = format!(r#"<wp:extent cx="{cx}" cy="{cy}"/>"#);
    let about = format!(r#"<wp:docPr id="{id}" name="Picture {id}" descr="{desc}"/>"#);
    let graphic = format!(
        r#"<a:graphic><a:graphicData uri="{PIC}"><pic:pic><pic:nvPicPr><pic:cNvPr id="{id}" name="Picture {id}" descr="{desc}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic>"#
    );
    let object = if picture.wrap.is_some() {
        let (across, down, wrap, behind) = hanging(picture);
        anchor(
            &names,
            id,
            behind,
            &format!("{across}{down}{size}{wrap}{about}{graphic}"),
        )
    } else {
        format!("<wp:inline{names}>{size}{about}{graphic}</wp:inline>")
    };
    Ok((format!("<w:r><w:drawing>{object}</w:drawing></w:r>"), clean))
}
/// The settings of the paragraph that holds a new picture.
fn seat(picture: &Picture) -> String {
    match (&picture.wrap, &picture.align) {
        (Some(_), _) => format!("<w:pPr>{TIGHT}</w:pPr>"),
        (None, Some(align)) => format!(r#"<w:pPr><w:jc w:val="{align}"/></w:pPr>"#),
        _ => String::new(),
    }
}

fn child<'a, 'b>(n: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == name)
}
fn number(n: Node<'_, '_>, name: &str) -> Option<u64> {
    n.attribute(name)?.parse().ok()
}
/// What can be said about one drawing. Nothing when it is not one plain picture that this writes back exactly.
pub(super) fn facts(draw: Node<'_, '_>, src: &str) -> Option<Picture> {
    let inline = draw.has_tag_name((WP, "inline"));
    if !(inline || draw.has_tag_name((WP, "anchor"))) || !src.get(draw.range())?.starts_with("<wp:") {
        return None;
    }
    let about = child(draw, "docPr")?;
    let on = |v: Option<&str>| matches!(v, Some("1" | "true" | "on"));
    if on(about.attribute("hidden")) || about.attributes().any(|a| a.namespace().is_some()) {
        return None;
    }
    let data = child(child(draw, "graphic")?, "graphicData")?;
    let mut inside = data.children().filter(Node::is_element);
    let picture = inside.next().filter(|n| n.has_tag_name((PIC, "pic")))?;
    // A cropped, turned or linked picture shows something else than its bytes.
    if inside.next().is_some()
        || picture.descendants().any(|n| match n.tag_name().name() {
            "srcRect" => n.attributes().any(|a| a.value() != "0"),
            "xfrm" => n.attributes().any(|a| a.value() != "0"),
            "blip" => n.attribute((REL, "link")).is_some(),
            _ => false,
        })
        || picture.descendants().filter(|n| n.has_tag_name((A, "blip"))).count() != 1
    {
        return None;
    }
    let size = child(draw, "extent")?;
    number(size, "cy").filter(|n| *n > 0)?;
    let mut found = Picture {
        data: String::new(),
        width: u32::try_from(number(size, "cx")? / EMU)
            .ok()
            .filter(|n| (1..=4096).contains(n))?,
        description: about.attribute("descr").unwrap_or_default().to_owned(),
        wrap: None,
        align: None,
        vertical: None,
        original: true,
    };
    if inline {
        return Some(found);
    }
    // Without its places in the usual form it could not be written again.
    child(draw, "positionH").and(child(draw, "positionV"))?;
    let kept = || Some(KEPT.to_owned());
    found.wrap = if child(draw, "wrapSquare").is_some() {
        Some("square".into())
    } else if child(draw, "wrapTopAndBottom").is_some() {
        Some("topBottom".into())
    } else if child(draw, "wrapNone").is_some() {
        Some(
            if on(draw.attribute("behindDoc")) {
                "behind"
            } else {
                "front"
            }
            .into(),
        )
    } else {
        kept()
    };
    let spot = |name: &str| {
        let n = child(draw, name)?;
        let at = child(n, "align").and_then(|a| a.text()).map(|t| t.trim().to_owned());
        let still = child(n, "posOffset")
            .and_then(|a| a.text())
            .is_some_and(|t| t.trim() == "0");
        Some((n.attribute("relativeFrom").unwrap_or_default().to_owned(), at, still))
    };
    found.align = match spot("positionH") {
        Some((from, Some(at), _)) if from == "margin" && matches!(at.as_str(), "left" | "center" | "right") => Some(at),
        _ => kept(),
    };
    found.vertical = match spot("positionV") {
        Some((from, Some(at), _)) if from == "margin" && matches!(at.as_str(), "top" | "bottom") => Some(at),
        Some((from, None, true)) if from == "paragraph" => None,
        _ => kept(),
    };
    Some(found)
}
/// The drawing of a paragraph that holds one picture and nothing else.
fn only<'a, 'b>(p: Node<'a, 'b>) -> Option<Node<'a, 'b>> {
    if !p.has_tag_name((W, "p")) {
        return None;
    }
    let mut runs = None;
    for n in p.children().filter(Node::is_element) {
        if n.has_tag_name((W, "r")) && runs.is_none() {
            runs = Some(n);
        } else if !["pPr", "proofErr", "bookmarkStart", "bookmarkEnd"]
            .iter()
            .any(|name| n.has_tag_name((W, *name)))
        {
            return None;
        }
    }
    let mut inside = runs?
        .children()
        .filter(|n| n.is_element() && !n.has_tag_name((W, "rPr")));
    let drawing = inside.next().filter(|n| n.has_tag_name((W, "drawing")))?;
    let mut draws = drawing.children().filter(Node::is_element);
    let draw = draws.next()?;
    (inside.next().is_none() && draws.next().is_none()).then_some(draw)
}
/// A paragraph of the file whose picture can get another size, place or description.
pub(super) fn recognise(p: Node<'_, '_>, src: &str) -> Option<Picture> {
    let mut found = facts(only(p)?, src)?;
    if found.wrap.is_none() {
        found.align = format::read(p).and_then(|f| f.align).filter(|a| a != "both");
    }
    Some(found)
}
/// Why a picture of the file is not shown while writing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Unseen {
    /// Its file, or all pictures together, are too large.
    Room,
    /// This cannot draw it.
    Kind,
}
/// The small copies that are shown while writing. The same part can stand in thousands of places, so it is decoded
/// once, and all of them together stay within a fixed room.
pub(super) struct Gallery<'a> {
    parts: HashMap<&'a str, &'a [u8]>,
    /// The parts by the names that the text has for them.
    names: HashMap<String, String>,
    done: HashMap<String, std::result::Result<String, Unseen>>,
    pixels: u64,
    room: usize,
    /// One did not fit any more.
    full: bool,
}
impl<'a> Gallery<'a> {
    const ROOM: usize = 6 << 20;
    const PIXELS: u64 = 160_000_000;
    const MOST: usize = 500;

    pub(super) fn open(parts: &'a Parts) -> Self {
        let mut names = HashMap::new();
        if let Ok(doc) = xml(parts, RELS).and_then(tree) {
            for r in doc.root_element().children() {
                let target = r.attribute("Target").filter(|_| r.attribute("TargetMode").is_none());
                let name = target.map(|t| t.trim_start_matches("/word/"));
                let name = name.filter(|n| n.starts_with("media/") && !n.contains(".."));
                if let Some((id, name)) = r.attribute("Id").zip(name) {
                    names.entry(id.to_owned()).or_insert_with(|| format!("word/{name}"));
                }
            }
        }
        Self {
            parts: parts.iter().map(|p| (p.0.as_str(), p.1.as_slice())).collect(),
            names,
            done: HashMap::new(),
            pixels: Self::PIXELS,
            room: Self::ROOM,
            full: false,
        }
    }
    pub(super) fn copy(&mut self, p: Node<'_, '_>) -> std::result::Result<String, Unseen> {
        let blip = only(p).and_then(|n| n.descendants().find(|n| n.has_tag_name((A, "blip"))));
        let id = blip.and_then(|n| n.attribute((REL, "embed")));
        let name = id.and_then(|id| self.names.get(id)).ok_or(Unseen::Kind)?.clone();
        if !self.done.contains_key(&name) {
            let made = self.draw(&name);
            self.done.insert(name.clone(), made);
        }
        let data = self.done.get(&name).ok_or(Unseen::Kind)?.as_ref().map_err(|why| *why)?;
        match self.room.checked_sub(data.len()) {
            Some(left) => {
                self.room = left;
                Ok(data.clone())
            }
            None => {
                self.full = true;
                Err(Unseen::Room)
            }
        }
    }
    fn draw(&mut self, name: &str) -> std::result::Result<String, Unseen> {
        let data = *self.parts.get(name).ok_or(Unseen::Kind)?;
        // Once one did not fit, only a file that is small itself is worth the work.
        if data.len() > LARGEST || self.done.len() >= Self::MOST || self.full && data.len() > self.room {
            return Err(Unseen::Room);
        }
        let pixels = pixels(data).ok_or(Unseen::Kind)?;
        self.pixels = self
            .pixels
            .checked_sub(pixels)
            .filter(|_| pixels <= DENSEST)
            .ok_or(Unseen::Room)?;
        Ok(reduced(data, 640).ok_or(Unseen::Kind)?.data)
    }
}
/// Changes only what the person changed. Everything else about the picture keeps its words in the file.
pub(super) fn patch(p: Node<'_, '_>, src: &str, old: &Picture, new: &Picture) -> Result<String> {
    let draw = only(p).ok_or_else(bad)?;
    let same_place = (&old.wrap, &old.align, &old.vertical) == (&new.wrap, &new.align, &new.vertical);
    // A setting without a name here can stay, but nothing else can become one.
    let mut wanted = new.clone();
    for (now, was) in [
        (&mut wanted.wrap, &old.wrap),
        (&mut wanted.align, &old.align),
        (&mut wanted.vertical, &old.vertical),
    ] {
        if now.as_deref() == Some(KEPT) {
            if now != was {
                return Err(bad());
            }
            *now = None;
        }
    }
    if new.wrap.as_deref() == Some(KEPT) {
        wanted.wrap = Some("square".into());
    }
    // A longer description of the file can stay as it is.
    let long = new.description.len() > 1024 && new.description != old.description;
    if !new.data.is_empty() || !new.original || long || !wanted.placed() {
        return Err(bad());
    }
    let size = child(draw, "extent").ok_or_else(bad)?;
    let (mut cx, mut cy) = number(size, "cx").zip(number(size, "cy")).ok_or_else(bad)?;
    let mut edits = vec![];
    if old.width != new.width {
        if !(8..=1600).contains(&new.width) {
            return Err(large());
        }
        let wide = u64::from(new.width) * EMU;
        (cx, cy) = (wide, (u128::from(cy) * u128::from(wide) / u128::from(cx)) as u64);
        if cy == 0 || cy > TALL {
            return Err(super::FfError::invalid("Reduce the picture width to fit on a page."));
        }
        for n in draw
            .descendants()
            .filter(|n| n.has_tag_name((A, "ext")) && n.attribute("cx").is_some())
        {
            edits.push((n.range(), format!(r#"<a:ext xmlns:a="{A}" cx="{cx}" cy="{cy}"/>"#)));
        }
    }
    let raw = |n: Node<'_, '_>| {
        let (from, mut out) = (n.range().start, src[n.range()].to_owned());
        let inside = edits
            .iter()
            .filter(|(r, _)| n.range().start <= r.start && r.end <= n.range().end);
        for (range, text) in inside.rev() {
            out.replace_range(range.start - from..range.end - from, text);
        }
        out
    };
    let part = |name: &str| child(draw, name).map(raw).unwrap_or_default();
    let mut about = part("docPr");
    if old.description != new.description {
        let n = child(draw, "docPr").ok_or_else(bad)?;
        let tag = about[1..]
            .split([' ', '/', '>', '\n', '\t', '\r'])
            .next()
            .ok_or_else(bad)?
            .to_owned();
        let mut out = format!("<{tag}");
        for a in n.attributes().filter(|a| a.name() != "descr") {
            out.push_str(&format!(" {}=\"{}\"", a.name(), x(a.value())));
        }
        out.push_str(&format!(" descr=\"{}\">", x(&new.description)));
        out.extend(n.children().map(|c| &src[c.range()]));
        about = format!("{out}</{tag}>");
    }
    let measure = format!(r#"<wp:extent cx="{cx}" cy="{cy}"/>"#);
    let mut names = String::new();
    for ns in draw.namespaces() {
        if let Some(name) = ns.name().filter(|n| *n != "xml") {
            names.push_str(&format!(" xmlns:{name}=\"{}\"", x(ns.uri())));
        }
    }
    let tail = format!("{about}{}{}", part("cNvGraphicFramePr"), part("graphic"));
    let object = if same_place {
        // The container keeps its own settings, and only the size and the description are written again.
        let own = &src[draw.range()];
        let open = draw.first_element_child().ok_or_else(bad)?.range().start - draw.range().start;
        let mut out = own[..open].to_owned();
        for n in draw.children() {
            match n.tag_name().name() {
                "extent" => out.push_str(&measure),
                "docPr" => out.push_str(&about),
                // A size in percent of the page would win over the new one.
                "sizeRelH" | "sizeRelV" if old.width != new.width => {}
                "AlternateContent"
                    if old.width != new.width
                        && n.descendants().any(|c| c.tag_name().name().starts_with("sizeRel")) => {}
                _ => out.push_str(&raw(n)),
            }
        }
        out.push_str(&own[own.rfind("</").ok_or_else(bad)?..]);
        out
    } else if wanted.wrap.is_some() {
        let id = number(draw, "relativeHeight").unwrap_or(251_658_240).min(2_000_000_000);
        let (mut across, mut down, wrap, behind) = hanging(&wanted);
        let mut wrap = wrap.to_owned();
        if new.align.as_deref() == Some(KEPT) {
            across = part("positionH");
        }
        if new.vertical.as_deref() == Some(KEPT) {
            down = part("positionV");
        }
        if old.wrap == new.wrap {
            let is_wrap = |n: &Node<'_, '_>| n.tag_name().name().starts_with("wrap");
            wrap = draw.children().find(is_wrap).map(raw).ok_or_else(bad)?;
        }
        anchor(&names, id, behind, &format!("{across}{down}{measure}{wrap}{tail}"))
    } else {
        format!(r#"<wp:inline{names} distT="0" distB="0" distL="0" distR="0">{measure}{tail}</wp:inline>"#)
    };
    let props = child(p, "pPr");
    let mut changes = vec![];
    if new.wrap.is_none() {
        if props
            .and_then(|n| child(n, "spacing"))
            .is_some_and(|n| n.attribute((W, "lineRule")) == Some("exact"))
        {
            // A fixed line would cut the picture off.
            changes.push(("spacing", String::new()));
        }
        if old.align != new.align || old.wrap.is_some() {
            changes.push((
                "jc",
                wanted
                    .align
                    .map(|a| format!(r#"<w:jc w:val="{a}"/>"#))
                    .unwrap_or_default(),
            ));
        }
    } else if old.wrap.is_none() {
        changes.push(("spacing", TIGHT.to_owned()));
    }
    let own = &src[p.range()];
    let base = p.range().start;
    let mut out = own.to_owned();
    out.replace_range(draw.range().start - base..draw.range().end - base, &object);
    if !changes.is_empty() {
        let text = format::rewrite(src, props, "pPr", changes);
        let at = match props {
            Some(n) => n.range().start - base..n.range().end - base,
            None => {
                let at = p.first_element_child().ok_or_else(bad)?.range().start - base;
                at..at
            }
        };
        out.replace_range(at, &text);
    }
    Ok(out)
}
/// Puts the bytes into the package. `beside` lists what the part with the picture uses.
pub(super) fn keep(parts: &mut Parts, beside: &str, rid: &str, target: &str, clean: Vec<u8>) -> Result<()> {
    if !super::has(parts, beside) {
        set(parts, beside, rels(&[]))
    }
    if super::has(parts, &format!("word/{target}")) || xml(parts, beside)?.contains(&format!("\"{rid}\"")) {
        return Err(bad());
    }
    if !tree(xml(parts, TYPES)?)?
        .descendants()
        .any(|n| n.attribute("Extension") == Some("png") && n.attribute("ContentType") == Some("image/png"))
    {
        append(
            parts,
            TYPES,
            "Types",
            &format!("<Override PartName=\"/word/{target}\" ContentType=\"image/png\"/>"),
        )?;
    }
    append(
        parts,
        beside,
        "Relationships",
        &format!("<Relationship Id=\"{rid}\" Type=\"{REL}/image\" Target=\"{target}\"/>"),
    )?;
    parts.push((format!("word/{target}"), clean));
    Ok(())
}
pub(super) fn add(parts: &mut Parts, picture: &Picture, id: u64) -> Result<String> {
    let rid = format!("rPicture{id}");
    let (run, clean) = drawn(picture, id, &rid, TALL)?;
    keep(parts, RELS, &rid, &format!("media/picture{id}.png"), clean)?;
    Ok(format!("<w:p>{}{run}</w:p>", seat(picture)))
}
/// A picture of the file as it is shown while writing, small and without anything else that is in it.
pub(super) fn small(data: &[u8], width: Option<u64>, description: &str) -> Option<Picture> {
    let picture = reduced(data, 320)?;
    Some(Picture {
        width: width.map_or(picture.width, |w| (w / EMU).clamp(8, 600) as u32),
        description: description.chars().take(300).collect(),
        ..picture
    })
}
/// The largest file and the most pixels of one picture that is only shown.
const LARGEST: usize = 4 << 20;
const DENSEST: u64 = 50_000_000;
/// How many pixels a picture has, from its first bytes. Nothing when it is not of a kind that is shown.
fn pixels(data: &[u8]) -> Option<u64> {
    let kind = image::guess_format(data).ok()?;
    if !matches!(kind, image::ImageFormat::Jpeg | image::ImageFormat::Png) {
        return None;
    }
    let reader = image::ImageReader::with_format(std::io::Cursor::new(data), kind);
    let (w, h) = reader.into_dimensions().ok()?;
    Some(u64::from(w) * u64::from(h)).filter(|n| *n > 0)
}
/// Whether there are several pictures in one. All of them would be drawn before that is known in another way.
fn moving(data: &[u8]) -> bool {
    image::guess_format(data).is_ok_and(|kind| ff_imaging::metadata::frame_count(data, kind) > 1)
}
fn reduced(data: &[u8], side: u32) -> Option<Picture> {
    if data.len() > LARGEST || pixels(data)? > DENSEST || moving(data) {
        return None;
    }
    let mut decoded = ff_imaging::decode::decode(data, None).ok()?;
    let [frame] = &mut decoded.frames[..] else { return None };
    let (w, h) = (frame.image.width(), frame.image.height());
    // Made small first, so that turning it and its colours take little time.
    frame.image = frame.image.thumbnail(w.min(side), h.min(side));
    finish(&mut decoded).ok()?;
    let (across, down) = decoded.size();
    let turned = (across > down) != (w > h) && across != down;
    let mut clean = std::io::Cursor::new(Vec::new());
    decoded.image().write_to(&mut clean, image::ImageFormat::Png).ok()?;
    Some(Picture {
        data: STANDARD.encode(clean.into_inner()),
        width: if turned { usual(h, w) } else { usual(w, h) },
        ..Default::default()
    })
}
/// The width a picture gets before anybody chooses one.
fn usual(w: u32, h: u32) -> u32 {
    (900u64 * u64::from(w) / u64::from(h))
        .min(480)
        .min(u64::from(w))
        .max(48) as u32
}

fn still(data: &[u8]) -> Result<ff_imaging::Picture> {
    if moving(data) {
        return Err(super::FfError::invalid("Choose a still picture."));
    }
    let mut decoded = ff_imaging::decode::decode(data, None)?;
    if decoded.frames.len() != 1 {
        return Err(super::FfError::invalid("Choose a still picture."));
    }
    finish(&mut decoded)?;
    Ok(decoded)
}
fn finish(decoded: &mut ff_imaging::Picture) -> Result<()> {
    ff_imaging::geometry::orient(decoded)?;
    ff_imaging::metadata::to_srgb(decoded)
}

/// Embed a static, oriented PNG without camera metadata. The page tells the
/// person this is a reduced copy before they choose the input.
pub fn prepare(data: &[u8]) -> Result<Picture> {
    if data.len() > 24 << 20 {
        return Err(large());
    }
    if !matches!(
        image::guess_format(data),
        Ok(image::ImageFormat::Jpeg | image::ImageFormat::Png)
    ) {
        return Err(super::FfError::invalid("Choose a still PNG or JPEG picture."));
    }
    let decoded = still(data)?;
    let (w, h) = decoded.size();
    if w == 0 || h == 0 {
        return Err(bad());
    }
    for max in [1600, 1200, 900, 640, 480, 320] {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let img = decoded.image().thumbnail(max.min(w), max.min(h));
        img.write_to(&mut bytes, image::ImageFormat::Png).map_err(|_| bad())?;
        if bytes.position() <= 1 << 20 {
            return Ok(Picture {
                width: usual(w, h),
                description: String::new(),
                data: STANDARD.encode(bytes.into_inner()),
                wrap: None,
                align: None,
                vertical: None,
                original: false,
            });
        }
    }
    Err(large())
}
