//! A requested PNG becomes a local image part. Never follow an external URI.
use super::{append, bad, large, rels, set, tree, x, xml, Parts, Result, REL, RELS, TYPES};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    pub data: String,
    pub width: u32,
    pub description: String,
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
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).map_err(|_| bad())?;
    let mut clean = std::io::Cursor::new(Vec::new());
    image.write_to(&mut clean, image::ImageFormat::Png).map_err(|_| bad())?;
    if clean.position() > 4 << 20 {
        return Err(large());
    }
    Ok((clean.into_inner(), width, height))
}
/// A picture in a copy without pages. A web page can hold it, and the others say what it shows.
pub(super) fn text(out: &mut String, picture: &Picture, format: &str) -> Result<()> {
    let said = picture.description.trim();
    match format {
        "html" => {
            let (clean, ..) = checked(picture)?;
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
pub(super) fn add(parts: &mut Parts, picture: &Picture, id: u64) -> Result<String> {
    let (clean, width, height) = checked(picture)?;
    let cx = u64::from(picture.width) * 9525;
    let cy = cx * u64::from(height) / u64::from(width);
    if cy > 9_500_000 {
        return Err(super::FfError::invalid("Reduce the picture width to fit on a page."));
    }
    if !super::has(parts, RELS) {
        set(parts, RELS, rels(&[]))
    }
    let rid = format!("rPicture{id}");
    let target = format!("media/picture{id}.png");
    if super::has(parts, &format!("word/{target}")) || xml(parts, RELS)?.contains(&rid) {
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
        RELS,
        "Relationships",
        &format!("<Relationship Id=\"{rid}\" Type=\"{REL}/image\" Target=\"{target}\"/>"),
    )?;
    parts.push((format!("word/{target}"), clean));
    let desc = x(&picture.description);
    Ok(format!(
        r#"<w:p><w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:r="{REL}"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{id}" name="Picture {id}" descr="{desc}"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{id}" name="Picture {id}" descr="{desc}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    ))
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
    let mut decoded = ff_imaging::decode::decode(data, None)?;
    if decoded.frames.len() != 1 {
        return Err(super::FfError::invalid("Choose a still picture."));
    }
    ff_imaging::geometry::orient(&mut decoded)?;
    let (w, h) = decoded.size();
    if w == 0 || h == 0 {
        return Err(bad());
    }
    for max in [1600, 1200, 900, 640, 480, 320] {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let img = decoded.image().thumbnail(max.min(w), max.min(h));
        img.write_to(&mut bytes, image::ImageFormat::Png).map_err(|_| bad())?;
        if bytes.position() <= 1 << 20 {
            let width = (900u64 * u64::from(w) / u64::from(h))
                .min(480)
                .min(u64::from(w))
                .max(48) as u32;
            return Ok(Picture {
                width,
                description: String::new(),
                data: STANDARD.encode(bytes.into_inner()),
            });
        }
    }
    Err(large())
}
