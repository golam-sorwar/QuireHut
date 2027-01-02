//! Permanent redaction by reconstruction, and removal of hidden or active content.
use crate::{
    doc::{name, Doc},
    images, Pdfium,
};
use ff_core::{pages::parse_set, Area, FfError, RedactMark, RepeatMark, Result, SensitiveHit, SensitiveKind, Warning};
use image::DynamicImage;
use lopdf::{Dictionary, Object, ObjectId};
use std::collections::{HashMap, HashSet};

/// Padding in points around each mark, covering antialiased edges.
const PAD: f32 = 1.0;

/// Every area to remove: single marks, the same place on several pages, and whole pages.
pub fn marks(source: &[u8], single: &[RedactMark], repeat: &[RepeatMark], whole: &str) -> Result<Vec<RedactMark>> {
    let view = Pdfium::get()?.open(source.to_vec(), None)?;
    let mut out = single.to_vec();
    for r in repeat {
        for page in parse_set(&r.pages, view.pages)? {
            let (w, h) = view.size(page)?;
            if r.area.x >= w || r.area.y >= h || r.area.right() <= 0.0 || r.area.bottom() <= 0.0 {
                return Err(FfError::invalid(format!(
                    "a repeated area lies outside page {}, which has another size",
                    page + 1
                )));
            }
            out.push(RedactMark { page, area: r.area });
        }
    }
    if !whole.trim().is_empty() {
        for page in parse_set(whole, view.pages)? {
            let (w, h) = view.size(page)?;
            out.push(RedactMark {
                page,
                area: Area { x: 0.0, y: 0.0, w, h },
            });
        }
    }
    Ok(out)
}

/// Omit the old page tree and article beads (/B) before following references.
/// Apply this list only to the page. A font or other resource can have any of these names.
const SKIP_PAGE_KEYS: &[&[u8]] = &[
    b"Parent",
    b"StructParent",
    b"StructParents",
    b"B",
    b"Tabs",
    b"PieceInfo",
    b"Metadata",
    b"AA",
];

/// Builds a new document. Pages with a mark are rebuilt from cleaned pixels; other pages keep
/// their content, with the same cleaning as sanitising. The marked areas must be gone.
pub fn redact(
    source: &[u8],
    marks: &[RedactMark],
    dpi: f32,
    colour: &str,
    forbidden: &[String],
) -> Result<(Vec<u8>, usize)> {
    redact_with_warnings(source, marks, dpi, colour, forbidden).map(|(b, n, _)| (b, n))
}

fn warn_pages(warnings: &mut Vec<Warning>, code: &str, pages: impl Iterator<Item = usize>) {
    let mut list: Vec<_> = pages.collect();
    if !list.is_empty() {
        list.sort_unstable();
        list.dedup();
        warnings.push(Warning::new(
            code,
            list.iter().map(|p| (p + 1).to_string()).collect::<Vec<_>>().join(", "),
        ));
    }
}

/// Like [`redact`], with warnings about changes to unmarked pages and words that also appear there.
pub fn redact_with_warnings(
    source: &[u8],
    marks: &[RedactMark],
    dpi: f32,
    colour: &str,
    forbidden: &[String],
) -> Result<(Vec<u8>, usize, Vec<Warning>)> {
    if marks.is_empty() {
        return Err(FfError::invalid("mark at least one area"));
    }
    if !(72.0..=600.0).contains(&dpi) {
        return Err(FfError::invalid("choose a resolution from 72 to 600 DPI"));
    }
    let c = ff_imaging::geometry::colour(colour)?;
    let lib = Pdfium::get()?;
    let view = lib.open(source.to_vec(), None)?;
    if marks.iter().any(|m| m.page >= view.pages) {
        return Err(FfError::invalid("a mark lies on a missing page"));
    }
    let redacted: HashSet<usize> = marks.iter().map(|m| m.page).collect();
    let terms: Vec<String> = forbidden.iter().map(|t| squeeze(t)).filter(|t| !t.is_empty()).collect();
    // PDFium renders widget appearances but does not include them in page text.
    if !terms.is_empty() {
        let src_doc = Doc::open(source, None)?;
        for field in crate::forms::fields(&src_doc) {
            let Some(page) = field.page else { continue };
            let value = squeeze(&field.value);
            let area = field.area;
            if terms.iter().any(|term| value.contains(term))
                && !marks.iter().any(|m| {
                    m.page == page
                        && m.area.x <= area.x
                        && m.area.y <= area.y
                        && m.area.right() >= area.right()
                        && m.area.bottom() >= area.bottom()
                })
            {
                return Err(FfError::verify(format!(
                    "mark the entire affected form field on page {}",
                    page + 1
                )));
            }
        }
    }
    let mut out = Doc::blank();
    let new_page_ids: Vec<ObjectId> = (0..view.pages).map(|_| out.d.new_object_id()).collect();
    let k = dpi / 72.0;
    let mut boxes: Vec<Vec<[u32; 4]>> = vec![vec![]; view.pages];
    let mut rasterized: HashSet<usize> = redacted.clone();
    let mut warnings: Vec<Warning> = vec![];
    let mut comments_left_out: HashSet<usize> = HashSet::new();
    // Prepare a cleaned source for copying kept pages. Nothing of the original metadata,
    // attachments, scripts, thumbnails, signatures, hidden data or earlier versions survives.
    // Comments and form fields on kept pages are flattened onto the page, or warned if they cannot
    // be drawn.
    let mut cleaned_src = None;
    let mut src_page_ids = vec![];
    let mut page_map: HashMap<ObjectId, ObjectId> = HashMap::new();
    let mut old_tree_ids: HashSet<ObjectId> = HashSet::new();
    let mut resolved_names: HashMap<Vec<u8>, Object> = HashMap::new();
    if (0..view.pages).any(|p| !redacted.contains(&p)) {
        let mut s = Doc::open(source, None)?;
        resolved_names = resolve_names(&s);
        old_tree_ids = tree_ids(&s);
        src_page_ids = s.page_ids();
        for (p, &old_id) in src_page_ids.iter().enumerate() {
            if let Some(&new_id) = new_page_ids.get(p) {
                page_map.insert(old_id, new_id);
            }
        }
        let kept_page_ids: Vec<ObjectId> = src_page_ids
            .iter()
            .enumerate()
            .filter(|(p, _)| !redacted.contains(p))
            .map(|(_, &id)| id)
            .collect();
        let (painted, missed) = crate::annot::flatten_pages(&mut s, &kept_page_ids, true, true)?;
        for (p, id) in src_page_ids.iter().enumerate() {
            if missed.contains(id) {
                comments_left_out.insert(p);
            }
        }
        warn_pages(&mut warnings, "comments-left-out", comments_left_out.iter().copied());
        warn_pages(
            &mut warnings,
            "annotations-flattened",
            src_page_ids
                .iter()
                .enumerate()
                .filter_map(|(p, id)| painted.contains(id).then_some(p)),
        );
        let lost_text = crate::clean::clean_with_text_report(&mut s, &SHARED_CLEAN)?;
        warn_pages(
            &mut warnings,
            "searchable-text-removed",
            lost_text.into_iter().filter(|p| !redacted.contains(p)),
        );
        crate::clean::trim_form_pictures(&mut s)?;
        let root = s.root_id()?;
        s.dict_mut(root)?.remove(b"Outlines");
        old_tree_ids.extend(tree_ids(&s));
        cleaned_src = Some(s);
    }
    let mut rebuilt_pictures = vec![];
    if let Some(s) = cleaned_src.as_mut() {
        for p in 0..view.pages {
            if redacted.contains(&p) {
                continue;
            }
            let page_id = src_page_ids
                .get(p)
                .copied()
                .ok_or_else(|| FfError::damaged("a page is missing"))?;
            let mut kept = kept_page(s, page_id, &src_page_ids, &resolved_names, &old_tree_ids)?;
            let id = kept.page(0)?;
            if !terms.is_empty() {
                // Check the page with the same sanitised links the saved copy receives.
                check_kept_page(&view, &kept, id, p, forbidden, &terms, &tree_ids(&kept))?;
            }
            if kept_page_has_hidden_data(&mut kept, id)? {
                if rebuild_picture_background(s, page_id, &mut kept, id, dpi)? {
                    let mut checked = kept_page(s, page_id, &src_page_ids, &resolved_names, &old_tree_ids)?;
                    let checked_id = checked.page(0)?;
                    if !kept_page_has_hidden_data(&mut checked, checked_id)? {
                        rebuilt_pictures.push(p);
                        continue;
                    }
                }
                rasterized.insert(p);
            }
        }
    }

    warn_pages(&mut warnings, "rebuilt-page-pictures", rebuilt_pictures.into_iter());
    warn_pages(
        &mut warnings,
        "kept-pages-rasterized",
        rasterized.difference(&redacted).copied(),
    );
    let mut sanitized_view = None;
    let mut import_map: HashMap<ObjectId, ObjectId> = HashMap::new();
    for (p, page_boxes) in boxes.iter_mut().enumerate().take(view.pages) {
        if !rasterized.contains(&p) {
            let s = cleaned_src.as_ref().unwrap();
            let page_id = src_page_ids
                .get(p)
                .copied()
                .ok_or_else(|| FfError::damaged("a page is missing"))?;
            import_page(
                &mut out,
                s,
                page_id,
                &page_map,
                &src_page_ids,
                &resolved_names,
                &old_tree_ids,
                &mut import_map,
            )?;
            continue;
        }
        let (w, h) = view.size(p)?;
        let mut img = if redacted.contains(&p) {
            view.render(p, dpi)?
        } else {
            let sv = if let Some(v) = sanitized_view.as_ref() {
                v
            } else {
                let b = cleaned_src
                    .as_mut()
                    .ok_or_else(|| FfError::damaged("a page is missing"))?
                    .save()?;
                sanitized_view = Some(lib.open(b, None)?);
                sanitized_view.as_ref().unwrap()
            };
            sv.render(p, dpi)?
        };
        for m in marks.iter().filter(|m| m.page == p) {
            // Padding must never turn an empty or off-page mark into a successful redaction.
            let a = m.area;
            if !(a.w > 0.0 && a.h > 0.0 && a.x < w && a.y < h && a.right() > 0.0 && a.bottom() > 0.0) {
                return Err(FfError::invalid("a mark is empty or lies outside its page"));
            }
            let f = |v: f32, max: u32| (v * k).clamp(0.0, max as f32);
            let b = [
                f(m.area.x - PAD, img.width()).floor() as u32,
                f(m.area.y - PAD, img.height()).floor() as u32,
                f(m.area.right() + PAD, img.width()).ceil() as u32,
                f(m.area.bottom() + PAD, img.height()).ceil() as u32,
            ];
            if b[2] <= b[0] || b[3] <= b[1] {
                return Err(FfError::invalid("a mark lies outside its page"));
            }
            for y in b[1]..b[3] {
                for x in b[0]..b[2] {
                    img.put_pixel(x, y, image::Rgba([c[0], c[1], c[2], 255]));
                }
            }
            page_boxes.push(b);
        }
        // Rebuilding removes the text layer even when a missed word is still readable in the pixels.
        // Look up occurrences in the source while the cleaned image is available. Hidden text on a
        // flat background and cropped-out words leave no visible detail in their boxes.
        if !forbidden.is_empty() {
            let text = view.text(p)?;
            for term in forbidden {
                for (areas, _) in text.find(term, false, false) {
                    for a in areas {
                        let x = |v: f32| (v * k).clamp(0.0, img.width() as f32) as u32;
                        let y = |v: f32| (v * k).clamp(0.0, img.height() as f32) as u32;
                        let (left, top, right, bottom) = (x(a.x), y(a.y), x(a.right()), y(a.bottom()));
                        if left < right && top < bottom {
                            let first = img.get_pixel(left, top);
                            if (top..bottom).any(|j| (left..right).any(|i| img.get_pixel(i, j) != first)) {
                                return Err(FfError::verify(format!(
                                    "a removed term may still be visible on page {}; mark every occurrence",
                                    p + 1
                                )));
                            }
                        }
                    }
                }
            }
        }
        // Flat pages stay sharp without loss; photographic ones would become too large.
        let flat = distinct(&img) < 4096;
        let x = images::add_pixels(&mut out, &DynamicImage::ImageRgba8(img), (!flat).then_some(90))?;
        let s = out.add_stream(
            Dictionary::new(),
            format!("q {w:.3} 0 0 {h:.3} 0 0 cm /Im0 Do Q").into_bytes(),
        );
        out.d.objects.insert(
            new_page_ids[p],
            Object::Dictionary(Dictionary::from_iter([
                ("Type", name("Page")),
                ("MediaBox", crate::doc::rect([0.0, 0.0, w as f64, h as f64])),
                ("Contents", s.into()),
                (
                    "Resources",
                    Object::Dictionary(Dictionary::from_iter([(
                        "XObject",
                        Object::Dictionary(Dictionary::from_iter([("Im0", x.into())])),
                    )])),
                ),
            ])),
        );
    }
    out.set_pages(&new_page_ids)?;
    let bytes = out.save()?;
    let verify_warnings = verify(
        &bytes,
        &view,
        marks,
        &redacted,
        &rasterized,
        &comments_left_out,
        dpi,
        c,
        &boxes,
        forbidden,
    )?;
    warnings.extend(verify_warnings);
    Ok((bytes, view.pages, warnings))
}

fn check_kept_page(
    view: &crate::render::View,
    src: &Doc,
    page_id: ObjectId,
    page: usize,
    forbidden: &[String],
    terms: &[String],
    skip_ids: &HashSet<ObjectId>,
) -> Result<()> {
    let text = view.text(page)?;
    let plain = squeeze(&text.plain());
    for term in terms {
        if plain.contains(term) {
            return Err(FfError::verify(format!(
                "a removed term is on page {}; mark every occurrence",
                page + 1
            )));
        }
    }
    // Hidden content in the page's own objects or streams also counts.
    let mut used = HashSet::new();
    collect_used(src, page_id, &mut used, skip_ids, 0);
    for id in used {
        let Some(obj) = src.d.objects.get(&id) else { continue };
        if object_has_forbidden(obj, src, forbidden) {
            return Err(FfError::verify(format!(
                "a removed term is on page {}; mark every occurrence",
                page + 1
            )));
        }
    }
    Ok(())
}

fn object_has_forbidden(obj: &Object, doc: &Doc, forbidden: &[String]) -> bool {
    let needles: Vec<Vec<u8>> = forbidden
        .iter()
        .filter(|t| t.trim().len() > 1)
        .flat_map(|t| {
            [
                t.as_bytes().to_vec(),
                t.encode_utf16().flat_map(u16::to_be_bytes).collect(),
                t.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                t.bytes().map(|b| format!("{b:02X}")).collect::<String>().into_bytes(),
            ]
        })
        .collect();
    if needles.is_empty() {
        return false;
    }
    let hit = |b: &[u8]| needles.iter().any(|n| b.windows(n.len()).any(|w| w == n.as_slice()));
    fn strings(o: &Object, hit: &dyn Fn(&[u8]) -> bool) -> bool {
        match o {
            Object::String(b, _) | Object::Name(b) => hit(b),
            Object::Array(a) => a.iter().any(|o| strings(o, hit)),
            Object::Dictionary(d) => d.iter().any(|(_, o)| strings(o, hit)),
            Object::Stream(s) => s.dict.iter().any(|(_, o)| strings(o, hit)),
            _ => false,
        }
    }
    strings(obj, &hit) || matches!(obj, Object::Stream(s) if doc.stream_data(s).is_ok_and(|b| hit(&b)))
}

fn collect_used(doc: &Doc, id: ObjectId, out: &mut HashSet<ObjectId>, skip_ids: &HashSet<ObjectId>, depth: usize) {
    if depth > 64 || skip_ids.contains(&id) || !out.insert(id) {
        return;
    }
    let Some(obj) = doc.d.objects.get(&id) else { return };
    let mut refs = vec![];
    match obj {
        Object::Dictionary(page) if depth == 0 => {
            for (key, value) in page.iter() {
                if !SKIP_PAGE_KEYS.contains(&key.as_slice()) {
                    collect_all_refs(value, &mut refs);
                }
            }
        }
        _ => collect_all_refs(obj, &mut refs),
    }
    for r in refs {
        collect_used(doc, r, out, skip_ids, depth + 1);
    }
}

fn collect_all_refs(obj: &Object, out: &mut Vec<ObjectId>) {
    match obj {
        Object::Reference(r) => out.push(*r),
        Object::Array(a) => a.iter().for_each(|o| collect_all_refs(o, out)),
        Object::Dictionary(d) => d.iter().for_each(|(_, o)| collect_all_refs(o, out)),
        Object::Stream(s) => s.dict.iter().for_each(|(_, o)| collect_all_refs(o, out)),
        _ => {}
    }
}

fn tree_ids(src: &Doc) -> HashSet<ObjectId> {
    let mut set = HashSet::new();
    if let Ok(r) = src.root_id() {
        set.insert(r);
        if let Ok(cat) = src.dict(r) {
            if let Ok(p) = cat.get(b"Pages").and_then(Object::as_reference) {
                set.insert(p);
            }
        }
    }
    for (&id, obj) in &src.d.objects {
        if let Object::Dictionary(d) = obj {
            if d.has_type(b"Pages") || d.has_type(b"Catalog") {
                set.insert(id);
            }
        }
    }
    set
}

fn resolve_names(src: &Doc) -> HashMap<Vec<u8>, Object> {
    let raw = crate::outline::named(src);
    raw.iter()
        .filter_map(|(k, v)| crate::outline::explicit(src, &raw, v).map(|e| (k.clone(), e)))
        .collect()
}

fn resolve_dest(
    src: &Doc,
    names: &HashMap<Vec<u8>, Object>,
    dest: &Object,
    page_map: &HashMap<ObjectId, ObjectId>,
    src_page_ids: &[ObjectId],
) -> Option<Object> {
    let explicit = crate::outline::explicit(src, names, dest)?;
    let arr = explicit.as_array().ok()?;
    let first = arr.first()?;
    let new_page = match first {
        Object::Reference(r) => *page_map.get(r)?,
        n => {
            let idx = crate::doc::num(n).filter(|v| *v >= 0.0 && v.fract() == 0.0)? as usize;
            let old_id = *src_page_ids.get(idx)?;
            *page_map.get(&old_id)?
        }
    };
    let mut out = Vec::with_capacity(arr.len().max(2));
    out.push(Object::Reference(new_page));
    if let Some(mode) = arr.get(1).map(|o| src.get(o)) {
        let Object::Name(n) = mode else {
            return None;
        };
        out.push(Object::Name(n.clone()));
        for item in arr.iter().skip(2).take(8) {
            match src.get(item) {
                Object::Integer(i) => out.push(Object::Integer(*i)),
                Object::Real(f) if f.is_finite() => out.push(Object::Real(*f)),
                Object::Null => out.push(Object::Null),
                _ => return None,
            }
        }
    } else {
        out.push(name("Fit"));
    }
    Some(Object::Array(out))
}

fn is_link_dict(src: &Doc, obj: &Object) -> bool {
    src.get(obj)
        .as_dict()
        .is_ok_and(|d| d.get(b"Subtype").and_then(|s| src.get(s).as_name()).ok() == Some(b"Link"))
}

/// Maximum nesting depth when copying objects out of the source document.
const IMPORT_DEPTH: usize = 64;

fn is_safe_uri(bytes: &[u8]) -> bool {
    let text = match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            crate::doc::read_text(&Object::String(bytes.to_vec(), lopdf::StringFormat::Literal)).unwrap_or_default()
        }
    };
    let lower = text.trim_start().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

fn inline_number(src: &Doc, obj: &Object) -> Option<Object> {
    match src.get(obj) {
        Object::Integer(i) => Some(Object::Integer(*i)),
        Object::Real(f) if f.is_finite() => Some(Object::Real(*f)),
        _ => None,
    }
}

fn inline_num_array(src: &Doc, obj: &Object) -> Option<Object> {
    let arr = src.get(obj).as_array().ok()?;
    let out: Option<Vec<Object>> = arr.iter().map(|o| inline_number(src, o)).collect();
    Some(Object::Array(out?))
}

fn inline_border(src: &Doc, obj: &Object) -> Option<Object> {
    let arr = src.get(obj).as_array().ok()?;
    if !(3..=4).contains(&arr.len()) {
        return None;
    }
    let mut out = Vec::with_capacity(arr.len());
    for item in &arr[..3] {
        out.push(inline_number(src, item)?);
    }
    if let Some(dash) = arr.get(3) {
        out.push(inline_num_array(src, dash)?);
    }
    Some(Object::Array(out))
}

fn inline_bs(src: &Doc, obj: &Object) -> Option<Object> {
    let dict = src.get(obj).as_dict().ok()?;
    let mut out = Dictionary::new();
    if let Ok(t) = dict.get(b"Type") {
        if src.get(t).as_name().ok() == Some(b"Border") {
            out.set("Type", name("Border"));
        }
    }
    if let Ok(w) = dict.get(b"W") {
        if let Some(n) = inline_number(src, w) {
            out.set("W", n);
        }
    }
    if let Ok(s) = dict.get(b"S") {
        if let Ok(n) = src.get(s).as_name() {
            out.set("S", Object::Name(n.to_vec()));
        }
    }
    if let Ok(d) = dict.get(b"D") {
        if let Some(a) = inline_num_array(src, d) {
            out.set("D", a);
        }
    }
    (!out.is_empty()).then_some(Object::Dictionary(out))
}

fn normalize_link(
    src: &Doc,
    dict: &Dictionary,
    names: &HashMap<Vec<u8>, Object>,
    page_map: &HashMap<ObjectId, ObjectId>,
    src_page_ids: &[ObjectId],
) -> Option<Dictionary> {
    let mut out = Dictionary::new();
    if let Ok(t) = dict.get(b"Type") {
        if src.get(t).as_name().ok() == Some(b"Annot") {
            out.set("Type", name("Annot"));
        }
    }
    if src.get(dict.get(b"Subtype").ok()?).as_name().ok()? != b"Link" {
        return None;
    }
    out.set("Subtype", name("Link"));
    if let Ok(rect) = dict.get(b"Rect") {
        if let Some(Object::Array(a)) = inline_num_array(src, rect) {
            if a.len() == 4 {
                out.set("Rect", Object::Array(a));
            }
        }
    }
    if let Ok(qp) = dict.get(b"QuadPoints") {
        if let Some(Object::Array(a)) = inline_num_array(src, qp) {
            if !a.is_empty() && a.len() % 8 == 0 {
                out.set("QuadPoints", Object::Array(a));
            }
        }
    }
    if let Ok(c) = dict.get(b"C") {
        if let Some(Object::Array(a)) = inline_num_array(src, c) {
            if matches!(a.len(), 0 | 1 | 3 | 4) {
                out.set("C", Object::Array(a));
            }
        }
    }
    if let Ok(border) = dict.get(b"Border") {
        if let Some(b) = inline_border(src, border) {
            out.set("Border", b);
        }
    }
    if let Ok(bs) = dict.get(b"BS") {
        if let Some(b) = inline_bs(src, bs) {
            out.set("BS", b);
        }
    }
    if let Ok(h) = dict.get(b"H") {
        if let Ok(n) = src.get(h).as_name() {
            out.set("H", Object::Name(n.to_vec()));
        }
    }
    if let Ok(f) = dict.get(b"F") {
        if let Object::Integer(i) = src.get(f) {
            out.set("F", Object::Integer(*i));
        }
    }
    if let Ok(a_obj) = dict.get(b"A") {
        let a = src.get(a_obj).as_dict().ok()?;
        let action_type = a.get(b"S").and_then(|s| src.get(s).as_name()).ok()?;
        match action_type {
            b"URI" => {
                let uri = src.get(a.get(b"URI").ok()?);
                let Object::String(bytes, _) = uri else {
                    return None;
                };
                if !is_safe_uri(bytes) {
                    return None;
                }
                let mut clean_a = Dictionary::new();
                clean_a.set("S", name("URI"));
                clean_a.set("URI", uri.clone());
                out.set("A", Object::Dictionary(clean_a));
                Some(out)
            }
            b"GoTo" => {
                let d_obj = a.get(b"D").ok()?;
                let dest = resolve_dest(src, names, d_obj, page_map, src_page_ids)?;
                out.set("Dest", dest);
                Some(out)
            }
            _ => None,
        }
    } else if let Ok(dest_obj) = dict.get(b"Dest") {
        let dest = resolve_dest(src, names, dest_obj, page_map, src_page_ids)?;
        out.set("Dest", dest);
        Some(out)
    } else {
        None
    }
}

/// Copies a page and its allowed dependencies into `target`. Page references are remapped through
/// `page_map` without copying pages; references to old page trees or catalogs become `null`.
#[allow(clippy::too_many_arguments)]
fn import_page(
    target: &mut Doc,
    src: &Doc,
    page: ObjectId,
    page_map: &HashMap<ObjectId, ObjectId>,
    src_page_ids: &[ObjectId],
    names: &HashMap<Vec<u8>, Object>,
    old_tree_ids: &HashSet<ObjectId>,
    map: &mut HashMap<ObjectId, ObjectId>,
) -> Result<ObjectId> {
    struct Ctx<'a> {
        src: &'a Doc,
        page_map: &'a HashMap<ObjectId, ObjectId>,
        old_tree_ids: &'a HashSet<ObjectId>,
    }
    fn copy_obj(
        target: &mut Doc,
        ctx: &Ctx<'_>,
        old: ObjectId,
        map: &mut HashMap<ObjectId, ObjectId>,
        depth: usize,
    ) -> Result<Option<ObjectId>> {
        if depth > IMPORT_DEPTH {
            return Err(FfError::damaged("the document is nested too deeply to redact safely"));
        }
        if let Some(&new) = ctx.page_map.get(&old) {
            return Ok(Some(new));
        }
        if ctx.old_tree_ids.contains(&old) {
            return Ok(None);
        }
        let Some(raw) = ctx.src.d.objects.get(&old) else {
            return Ok(None);
        };
        if raw.as_dict().is_ok_and(|d| d.has_type(b"Page")) {
            return Ok(None);
        }
        if let Some(&new) = map.get(&old) {
            return Ok(Some(new));
        }
        let new = target.d.new_object_id();
        map.insert(old, new);
        let mut obj = raw.clone();
        remap_refs(&mut obj, target, ctx, map, depth + 1)?;
        target.d.objects.insert(new, obj);
        Ok(Some(new))
    }
    fn remap_refs(
        obj: &mut Object,
        target: &mut Doc,
        ctx: &Ctx<'_>,
        map: &mut HashMap<ObjectId, ObjectId>,
        depth: usize,
    ) -> Result<()> {
        if depth > IMPORT_DEPTH {
            return Err(FfError::damaged("the document is nested too deeply to redact safely"));
        }
        match obj {
            Object::Reference(r) => {
                let old = *r;
                match copy_obj(target, ctx, old, map, depth + 1)? {
                    Some(new) => *r = new,
                    None => *obj = Object::Null,
                }
            }
            Object::Array(a) => {
                for o in a {
                    remap_refs(o, target, ctx, map, depth + 1)?;
                }
            }
            Object::Dictionary(d) => {
                for (_, o) in d.iter_mut() {
                    remap_refs(o, target, ctx, map, depth + 1)?;
                }
            }
            Object::Stream(s) => {
                for (_, o) in s.dict.iter_mut() {
                    remap_refs(o, target, ctx, map, depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    let new_page = *page_map
        .get(&page)
        .ok_or_else(|| FfError::damaged("a page is missing"))?;
    let ctx = Ctx {
        src,
        page_map,
        old_tree_ids,
    };
    let mut page_dict = src.dict(page)?.clone();
    for key in SKIP_PAGE_KEYS {
        page_dict.remove(key);
    }

    let mut kept_annots = vec![];
    if let Some(annots_obj) = page_dict.remove(b"Annots") {
        if let Ok(arr) = src.get(&annots_obj).as_array() {
            for entry in arr {
                if !is_link_dict(src, entry) {
                    continue;
                }
                let Ok(raw_dict) = src.get(entry).as_dict() else {
                    continue;
                };
                let Some(remapped) = normalize_link(src, raw_dict, names, page_map, src_page_ids) else {
                    continue;
                };
                match entry {
                    Object::Reference(old_id) => {
                        let new_id = if let Some(&id) = map.get(old_id) {
                            id
                        } else {
                            let id = target.d.new_object_id();
                            map.insert(*old_id, id);
                            target.d.objects.insert(id, Object::Dictionary(remapped));
                            id
                        };
                        kept_annots.push(Object::Reference(new_id));
                    }
                    _ => kept_annots.push(Object::Dictionary(remapped)),
                }
            }
        }
    }

    let mut page_obj = Object::Dictionary(page_dict);
    remap_refs(&mut page_obj, target, &ctx, map, 0)?;
    // Attach normalized annotations after remapping so their new target ids are not remapped again.
    if !kept_annots.is_empty() {
        if let Object::Dictionary(d) = &mut page_obj {
            d.set("Annots", Object::Array(kept_annots));
        }
    }
    target.d.objects.insert(new_page, page_obj);
    Ok(new_page)
}

fn distinct(img: &image::RgbaImage) -> usize {
    let mut s = std::collections::HashSet::new();
    for p in img.pixels().step_by(7) {
        s.insert(p.0);
        if s.len() > 5000 {
            break;
        }
    }
    s.len()
}

fn kept_page(
    src: &Doc,
    page_id: ObjectId,
    src_page_ids: &[ObjectId],
    names: &HashMap<Vec<u8>, Object>,
    old_tree_ids: &HashSet<ObjectId>,
) -> Result<Doc> {
    let mut tmp = Doc::blank();
    let new_id = tmp.d.new_object_id();
    let mut page_map = HashMap::new();
    page_map.insert(page_id, new_id);
    let mut map = HashMap::new();
    let id = import_page(
        &mut tmp,
        src,
        page_id,
        &page_map,
        src_page_ids,
        names,
        old_tree_ids,
        &mut map,
    )?;
    tmp.set_pages(&[id])?;
    Ok(tmp)
}

/// Keep the text above a clipped scan when the background is a self-contained
/// drawing. Render just that drawing so no unused part of the scan travels with it.
fn rebuild_picture_background(
    src: &mut Doc,
    page: ObjectId,
    isolated: &mut Doc,
    id: ObjectId,
    dpi: f32,
) -> Result<bool> {
    let mut ops = crate::walk::decode(&isolated.page_content(id)?)?;
    let Some(start) = ops.iter().position(|op| op.operator == "BT") else {
        return Ok(false);
    };
    let text = ops.split_off(start);
    if text.iter().any(|op| op.operator == "Do") {
        return Ok(false);
    }
    let mut depth = 0;
    let mut picture = false;
    for op in &ops {
        match op.operator.as_str() {
            "q" => depth += 1,
            "Q" if depth > 0 => depth -= 1,
            "Do" if depth > 0 => picture = true,
            "cm" | "re" | "W" | "W*" | "n" | "m" | "l" | "h" | "c" | "v" | "y" if depth > 0 => {}
            _ => return Ok(false),
        }
    }
    if depth != 0 || !picture || crate::walk::walk(isolated, id)?.shows.iter().any(|s| s.path.len() != 1) {
        return Ok(false);
    }
    isolated.dict_mut(id)?.remove(b"Annots");
    isolated.set_page_content(id, crate::walk::encode(ops)?)?;
    let drawing = Pdfium::get()?.open(isolated.save_quickly()?, None)?;
    let (w, h) = drawing.size(0)?;
    // Keep at least the resolution used to compare the unmarked page with its original.
    let img = drawing.render(0, dpi.max(108.0))?;
    let image = images::add_pixels(src, &DynamicImage::ImageRgba8(img), None)?;
    src.set_page_content(page, crate::walk::encode(text)?)?;
    let mut resources = src.resources(page);
    resources.remove(b"XObject");
    src.dict_mut(page)?.set("Resources", resources);
    let key = src.add_resource(page, "XObject", "Background", image.into())?;
    src.draw(page, &format!("{} 0 0 {} 0 0 cm /{} Do", w, h, key), true)?;
    Ok(true)
}

fn kept_page_has_hidden_data(tmp: &mut Doc, id: ObjectId) -> Result<bool> {
    // Reachability alone is insufficient. A list shared with a marked page may
    // still reference an original scan that this page never paints.
    let mut unpainted: HashSet<_> = tmp
        .d
        .objects
        .iter()
        .filter_map(|(&id, obj)| {
            let s = obj.as_stream().ok()?;
            (tmp.key(&s.dict, "Subtype")?.as_name().ok()? == b"Image").then_some(id)
        })
        .collect();
    if !unpainted.is_empty() {
        let crop = tmp.geo(id)?.crop;
        for picture in crate::walk::walk(tmp, id)?.pictures {
            // A clipping path hides pixels on screen but leaves the whole scan extractable.
            let bounds = picture.matrix.bounds([0., 0., 1., 1.]);
            let clip = picture.at.clip.unwrap_or(crop);
            if picture.at.odd_clip
                || bounds[0] < crop[0].max(clip[0])
                || bounds[1] < crop[1].max(clip[1])
                || bounds[2] > crop[2].min(clip[2])
                || bounds[3] > crop[3].min(clip[3])
            {
                return Ok(true);
            }
            if let Some(id) = picture.id {
                unpainted.remove(&id);
            }
        }
        if !unpainted.is_empty() {
            return Ok(true);
        }
    }
    let bytes = tmp.save()?;
    Ok(crate::clean::find(&bytes, None)?
        .into_iter()
        .any(|f| SHARED_CLEAN.contains(&f.part)))
}

fn mark_pieces(source: &crate::render::View, marks: &[RedactMark]) -> Result<Vec<String>> {
    let mut texts: HashMap<usize, crate::render::PageText> = HashMap::new();
    let mut pieces = vec![];
    let mut seen = HashSet::new();
    for m in marks {
        let text = if let Some(t) = texts.get(&m.page) {
            t
        } else {
            let t = source.text(m.page)?;
            texts.entry(m.page).or_insert(t)
        };
        let mut buf = String::new();
        for (ch, area) in &text.chars {
            if m.area.intersects(area) {
                buf.push(*ch);
            } else if !buf.ends_with(' ') {
                buf.push(' ');
            }
        }
        for piece in buf.split(|c: char| !c.is_alphanumeric()) {
            if piece.chars().count() >= 4 {
                let key = piece.to_lowercase();
                if seen.insert(key.clone()) {
                    pieces.push(key);
                }
            }
        }
    }
    Ok(pieces)
}

fn bytes_contain_fold(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle))
}

fn bytes_contain_utf16_fold(haystack: &[u8], needle_utf16: &[u16], be: bool) -> bool {
    let byte_len = needle_utf16.len() * 2;
    if byte_len == 0 || haystack.len() < byte_len {
        return false;
    }
    let fold = |u: u16| -> u16 {
        if u <= 0x7F {
            (u as u8).to_ascii_lowercase() as u16
        } else {
            char::from_u32(u as u32)
                .and_then(|c| c.to_lowercase().next())
                .map_or(u, |c| c as u16)
        }
    };
    haystack.windows(byte_len).any(|w| {
        needle_utf16.iter().enumerate().all(|(i, &n)| {
            let pair = [w[i * 2], w[i * 2 + 1]];
            let code = if be {
                u16::from_be_bytes(pair)
            } else {
                u16::from_le_bytes(pair)
            };
            fold(code) == fold(n)
        })
    })
}

fn is_valid_sfnt(bytes: &[u8]) -> bool {
    const KNOWN_TAGS: &[&[u8; 4]] = &[
        b"CFF ", b"CFF2", b"DSIG", b"EBDT", b"EBLC", b"EBSC", b"GDEF", b"GPOS", b"GSUB", b"JSTF", b"MATH", b"OS/2",
        b"PCLT", b"VDMX", b"VORG", b"BASE", b"CBDT", b"CBLC", b"COLR", b"CPAL", b"STAT", b"SVG ", b"avar", b"cmap",
        b"cvt ", b"fpgm", b"fvar", b"gasp", b"glyf", b"gvar", b"hdmx", b"head", b"hhea", b"hmtx", b"kern", b"loca",
        b"maxp", b"meta", b"name", b"post", b"prep", b"sbix", b"vhea", b"vmtx", b"feat", b"morx", b"trak",
    ];
    if bytes.len() < 12 {
        return false;
    }
    if !matches!(&bytes[..4], [0x00, 0x01, 0x00, 0x00] | b"true" | b"typ1" | b"OTTO") {
        return false;
    }
    let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    if num_tables == 0 || num_tables > 256 {
        return false;
    }
    let dir_end = match 12usize.checked_add(num_tables * 16) {
        Some(v) if v <= bytes.len() => v,
        _ => return false,
    };
    let (mut has_head, mut has_hhea, mut has_maxp) = (false, false, false);
    let mut max_end = dir_end;
    let mut ranges: Vec<(usize, usize)> = Vec::with_capacity(num_tables);
    for i in 0..num_tables {
        let rec = &bytes[12 + i * 16..12 + (i + 1) * 16];
        let tag: [u8; 4] = [rec[0], rec[1], rec[2], rec[3]];
        if !KNOWN_TAGS.contains(&&tag) {
            return false;
        }
        let offset = u32::from_be_bytes([rec[8], rec[9], rec[10], rec[11]]) as usize;
        let len = u32::from_be_bytes([rec[12], rec[13], rec[14], rec[15]]) as usize;
        let end = match offset.checked_add(len) {
            Some(e) if offset >= dir_end && e <= bytes.len() => e,
            _ => return false,
        };
        let aligned_end = end.checked_add(3).map_or(bytes.len(), |v| v & !3).min(bytes.len());
        max_end = max_end.max(aligned_end);
        if tag == *b"head" {
            if len < 54 || bytes[offset + 12..offset + 16] != [0x5F, 0x0F, 0x3C, 0xF5] {
                return false;
            }
            has_head = true;
        } else if tag == *b"hhea" {
            if len < 36 {
                return false;
            }
            has_hhea = true;
        } else if tag == *b"maxp" {
            if len < 6 {
                return false;
            }
            has_maxp = true;
        }
        ranges.push((offset, end));
    }
    if !(has_head && has_hhea && has_maxp) || max_end < bytes.len() {
        return false;
    }
    ranges.sort_unstable();
    !ranges.windows(2).any(|w| w[0].1 > w[1].0)
}

fn is_real_font_stream(doc: &Doc, id: ObjectId, key: &[u8]) -> bool {
    let Ok(Object::Stream(s)) = doc.d.get_object(id) else {
        return false;
    };
    let Ok(bytes) = doc.stream_data(s) else {
        return false;
    };
    match key {
        b"FontFile2" | b"FontFile3" => is_valid_sfnt(&bytes),
        _ => false,
    }
}

fn real_font_streams(doc: &Doc) -> HashSet<ObjectId> {
    let mut out = HashSet::new();
    let check_descriptor = |doc: &Doc, font_dict: &Dictionary, out: &mut HashSet<ObjectId>| {
        let Some(desc_obj) = font_dict.get(b"FontDescriptor").ok() else {
            return;
        };
        let Ok(desc) = doc.get(desc_obj).as_dict() else {
            return;
        };
        if !desc.has_type(b"FontDescriptor") {
            return;
        }
        for key in [b"FontFile".as_slice(), b"FontFile2".as_slice(), b"FontFile3".as_slice()] {
            if let Ok(r) = desc.get(key).and_then(Object::as_reference) {
                if is_real_font_stream(doc, r, key) {
                    out.insert(r);
                }
            }
        }
    };
    for pid in doc.page_ids() {
        let Ok(pdict) = doc.dict(pid) else { continue };
        let Some(res) = pdict.get(b"Resources").ok().and_then(|o| doc.get(o).as_dict().ok()) else {
            continue;
        };
        let Some(fonts) = res.get(b"Font").ok().and_then(|o| doc.get(o).as_dict().ok()) else {
            continue;
        };
        for (_, font_obj) in fonts.iter() {
            let Ok(font_dict) = doc.get(font_obj).as_dict() else {
                continue;
            };
            if let Ok(t) = font_dict.get(b"Type").and_then(|o| doc.get(o).as_name()) {
                if t != b"Font" {
                    continue;
                }
            }
            check_descriptor(doc, font_dict, &mut out);
            if let Some(arr) = font_dict
                .get(b"DescendantFonts")
                .ok()
                .and_then(|o| doc.get(o).as_array().ok())
            {
                for item in arr {
                    if let Ok(sub_font) = doc.get(item).as_dict() {
                        check_descriptor(doc, sub_font, &mut out);
                    }
                }
            }
        }
    }
    out
}

fn obj_contains_piece(doc: &Doc, obj: &Object, utf8: &[u8], utf16: &[u16], skip_stream: bool, packed: bool) -> bool {
    let hit = |b: &[u8]| {
        bytes_contain_fold(b, utf8)
            || bytes_contain_utf16_fold(b, utf16, true)
            || bytes_contain_utf16_fold(b, utf16, false)
    };
    fn strings(o: &Object, hit: &dyn Fn(&[u8]) -> bool, packed: bool) -> bool {
        match o {
            Object::String(b, _) => hit(b),
            Object::Name(b) => packed && hit(b),
            Object::Array(a) => a.iter().any(|o| strings(o, hit, packed)),
            Object::Dictionary(d) => d.iter().any(|(key, value)| {
                let page_type = key == b"Type" && matches!(value, Object::Name(n) if n == b"Page" || n == b"Pages");
                let page_tree = key == b"Pages" && d.has_type(b"Catalog") && value.as_reference().is_ok();
                (packed && !page_tree && hit(key)) || (!page_type && strings(value, hit, packed))
            }),
            Object::Stream(s) => s.dict.iter().any(|(_, o)| strings(o, hit, false)),
            _ => false,
        }
    }
    strings(obj, &hit, packed)
        || (!skip_stream && matches!(obj, Object::Stream(s) if doc.stream_data(s).is_ok_and(|b| hit(&b))))
}

/// Fails closed: any doubt withholds the file.
#[allow(clippy::too_many_arguments)]
fn verify(
    bytes: &[u8],
    source: &crate::render::View,
    marks: &[RedactMark],
    redacted: &HashSet<usize>,
    rasterized: &HashSet<usize>,
    comments_left_out: &HashSet<usize>,
    dpi: f32,
    c: [u8; 4],
    boxes: &[Vec<[u32; 4]>],
    forbidden: &[String],
) -> Result<Vec<Warning>> {
    let v = Pdfium::get()?.open(bytes.to_vec(), None)?;
    if v.pages != source.pages {
        return Err(FfError::verify("pages are missing from the redacted copy"));
    }
    for (p, bs) in boxes.iter().enumerate().take(v.pages) {
        if rasterized.contains(&p) {
            if !v.text(p)?.plain().trim().is_empty() {
                return Err(FfError::verify("text survived in the redacted copy"));
            }
            if bs.is_empty() {
                continue;
            }
            let img = v.render(p, dpi)?;
            for b in bs {
                // Interior pixels must be the fill; the outermost ring may blend with neighbours.
                for y in b[1] + 2..b[3].saturating_sub(2).min(img.height()) {
                    for x in b[0] + 2..b[2].saturating_sub(2).min(img.width()) {
                        let q = img.get_pixel(x, y);
                        if (0..3).any(|i| q[i].abs_diff(c[i]) > 24) {
                            return Err(FfError::verify(format!(
                                "a marked area on page {} is still visible",
                                p + 1
                            )));
                        }
                    }
                }
            }
        } else {
            // Kept pages must look the same as before.
            let (sw, sh) = source.size(p)?;
            let k = (1000.0 / sw.max(sh)).min(1.5);
            let (w, h) = (((sw * k) as u32).max(1), ((sh * k) as u32).max(1));
            let with_annots = !comments_left_out.contains(&p);
            let (a, b) = (
                source.tile(p, k, 0, 0, w, h, with_annots)?,
                v.tile(p, k, 0, 0, w, h, with_annots)?,
            );
            let other = a
                .pixels()
                .zip(b.pixels())
                .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 8))
                .count();
            if other > (w as usize * h as usize / 200).max(8) {
                return Err(FfError::verify(format!("a kept page changed on page {}", p + 1)));
            }
        }
    }
    let d = Doc::open(bytes, None)?;
    let page_count =
        d.d.objects
            .values()
            .filter(|o| o.as_dict().is_ok_and(|dict| dict.has_type(b"Page")))
            .count();
    let pages_count =
        d.d.objects
            .values()
            .filter(|o| o.as_dict().is_ok_and(|dict| dict.has_type(b"Pages")))
            .count();
    if page_count != v.pages || pages_count != 1 {
        return Err(FfError::verify("unexpected page objects survived in the redacted copy"));
    }
    let root = d.root_id()?;
    let mut reachable = HashSet::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if !reachable.insert(id) {
            continue;
        }
        if let Some(obj) = d.d.objects.get(&id) {
            let mut refs = vec![];
            collect_all_refs(obj, &mut refs);
            stack.extend(refs);
        }
    }
    if d.d.objects.iter().any(|(id, o)| {
        if reachable.contains(id) {
            return false;
        }
        let dict = match o {
            Object::Dictionary(d) => Some(d),
            Object::Stream(s) => Some(&s.dict),
            _ => None,
        };
        !dict.is_some_and(|d| d.has_type(b"XRef") || d.has_type(b"ObjStm"))
    }) {
        return Err(FfError::verify("unreachable objects survived in the redacted copy"));
    }
    if contains(&d, bytes, forbidden) {
        return Err(FfError::verify("a redacted term was found in the saved file"));
    }
    if d.info().is_some()
        || d.catalog()?
            .iter()
            .any(|(k, _)| !matches!(k.as_slice(), b"Type" | b"Pages"))
    {
        return Err(FfError::verify("unexpected document data survived"));
    }
    // Check text under each mark from the source against all streams and strings in the result.
    let mut warnings = vec![];
    let pieces = mark_pieces(source, marks)?;
    if !pieces.is_empty() {
        let mut kept_visible: HashMap<usize, String> = HashMap::new();
        for p in 0..v.pages {
            if redacted.contains(&p) {
                continue;
            }
            let text = if rasterized.contains(&p) {
                source.text(p)?.plain()
            } else {
                v.text(p)?.plain()
            };
            kept_visible.insert(p, text.to_lowercase());
        }
        let out_pages = d.page_ids();
        let mut kept_owners: HashMap<ObjectId, HashSet<usize>> = HashMap::new();
        for (p, &pid) in out_pages.iter().enumerate() {
            if rasterized.contains(&p) {
                continue;
            }
            let Ok(pdict) = d.dict(pid) else { continue };
            let mut refs = vec![];
            for key in [b"Contents".as_slice(), b"Resources".as_slice()] {
                if let Ok(obj) = pdict.get(key) {
                    collect_all_refs(obj, &mut refs);
                }
            }
            let mut seen = HashSet::new();
            while let Some(id) = refs.pop() {
                if !seen.insert(id) {
                    continue;
                }
                kept_owners.entry(id).or_default().insert(p);
                if let Some(obj) = d.d.objects.get(&id) {
                    collect_all_refs(obj, &mut refs);
                }
            }
        }
        let font_streams = real_font_streams(&d);
        let mut elsewhere_pages: HashSet<usize> = HashSet::new();
        for piece in &pieces {
            let utf8 = piece.as_bytes();
            let utf16: Vec<u16> = piece.encode_utf16().collect();
            // Every file contains /Type /Page, /Type /Pages and the catalog's /Pages.
            // Only for words matching that syntax, inspect the decoded objects instead
            // of also matching the writer's packed representation.
            let page_syntax = bytes_contain_fold(b"Pages", utf8);
            for (&p, vis) in &kept_visible {
                if vis.contains(piece.as_str()) {
                    elsewhere_pages.insert(p);
                }
            }
            for (&id, obj) in &d.d.objects {
                let skip_stream = font_streams.contains(&id)
                    || matches!(obj, Object::Stream(s) if page_syntax && !reachable.contains(&id) && s.dict.has_type(b"ObjStm"))
                    || matches!(obj, Object::Stream(s) if s.dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Image"));
                let packed = page_syntax
                    && matches!(
                        d.d.reference_table.get(id.0),
                        Some(lopdf::xref::XrefEntry::Compressed { .. })
                    );
                if obj_contains_piece(&d, obj, utf8, &utf16, skip_stream, packed) {
                    // Packed objects cannot be page content streams.
                    let ok_on_kept = !packed
                        && kept_owners.get(&id).is_some_and(|owners| {
                            owners
                                .iter()
                                .any(|p| kept_visible.get(p).is_some_and(|vis| vis.contains(piece.as_str())))
                        });
                    if !ok_on_kept {
                        return Err(FfError::verify("redacted text was found in the saved file"));
                    }
                }
            }
        }
        warn_pages(&mut warnings, "same-words-elsewhere", elsewhere_pages.into_iter());
    }
    // The second look is the one used for any file, and knows nothing about how this one was made.
    if let Some(f) = crate::clean::find(bytes, None)?
        .into_iter()
        .find(|f| SHARED_CLEAN.contains(&f.part))
    {
        return Err(FfError::verify(format!(
            "hidden data was found in the result: {:?}",
            f.part
        )));
    }
    Ok(warnings)
}

fn squeeze(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}
/// Whether a recognised word may be kept: it must not touch a removed area.
pub fn may_keep(word: &str, a: &Area, page: usize, marks: &[RedactMark]) -> bool {
    !word.trim().is_empty() && !marks.iter().any(|m| m.page == page && m.area.intersects(a))
}
/// Checks the words added to a redacted copy on their own. Any doubt withholds the file.
pub fn verify_words(bytes: &[u8], marks: &[RedactMark], forbidden: &[String]) -> Result<()> {
    let v = Pdfium::get()?.open(bytes.to_vec(), None)?;
    let terms: Vec<String> = forbidden.iter().map(|t| squeeze(t)).filter(|t| t.len() > 1).collect();
    let mut all = String::new();
    for p in 0..v.pages {
        let t = v.text(p)?;
        for (c, a) in t.chars.iter().filter(|c| !c.0.is_whitespace() && c.0 != '\0') {
            let (x, y) = (a.x + a.w / 2.0, a.y + a.h / 2.0);
            if marks
                .iter()
                .any(|m| m.page == p && m.area.x < x && x < m.area.right() && m.area.y < y && y < m.area.bottom())
            {
                return Err(FfError::verify(format!(
                    "recognised text (“{c}”) lies inside a removed area on page {}",
                    p + 1
                )));
            }
        }
        all += &squeeze(&t.plain());
    }
    if terms.iter().any(|t| all.contains(t)) {
        return Err(FfError::verify(
            "a removed term is still readable elsewhere on the pages; mark every place where it appears",
        ));
    }
    if contains(&Doc::open(bytes, None)?, bytes, forbidden) {
        return Err(FfError::verify("a redacted term was found in the saved file"));
    }
    Ok(())
}

/// Digits of the scripts people write numbers in.
fn digit(c: char) -> Option<u32> {
    let c32 = c as u32;
    [0x30, 0x660, 0x6F0, 0x966, 0x9E6, 0xFF10]
        .into_iter()
        .find_map(|z| c32.checked_sub(z).filter(|d| *d < 10))
}
fn luhn(d: &[u32]) -> bool {
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| match (i % 2, *d) {
            (0, d) => d,
            (_, d) if d > 4 => d * 2 - 9,
            (_, d) => d * 2,
        })
        .sum();
    sum.is_multiple_of(10)
}
/// The check digits of an international bank account number.
fn iban(s: &str) -> bool {
    let b = s.as_bytes();
    let shape = (15..=34).contains(&b.len())
        && b[..2].iter().all(u8::is_ascii_uppercase)
        && b[2..4].iter().all(u8::is_ascii_digit)
        && b.iter().all(|c| c.is_ascii_digit() || c.is_ascii_uppercase());
    shape
        && b[4..].iter().chain(&b[..4]).fold(0u32, |r, c| match c {
            b'0'..=b'9' => (r * 10 + (c - b'0') as u32) % 97,
            c => (r * 100 + (c - b'A') as u32 + 10) % 97,
        }) == 1
}
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
/// Length of a date that starts here, such as 31/01/2026, 2026-01-31 or 31 January 2026.
fn date(h: &[char]) -> Option<usize> {
    let run = |i: usize| h[i.min(h.len())..].iter().take_while(|c| digit(**c).is_some()).count();
    let value = |i: usize, n: usize| h[i..i + n].iter().filter_map(|c| digit(*c)).fold(0, |a, d| a * 10 + d);
    let a = run(0);
    if a == 0 || a == 3 || a > 4 {
        return None;
    }
    let sep = *h.get(a)?;
    if matches!(sep, '/' | '-' | '.') {
        let b = run(a + 1);
        let c = run(a + b + 2);
        if (1..=2).contains(&b)
            && h.get(a + 1 + b) == Some(&sep)
            && (a == 4 && (1..=2).contains(&c) || a < 3 && (c == 4 || c == 2))
        {
            let (x, y) = (value(a + 1, b), if a == 4 { value(a + b + 2, c) } else { value(0, a) });
            return ((1..=31).contains(&x) && (1..=31).contains(&y) && x.min(y) <= 12).then_some(a + b + c + 2);
        }
        return None;
    }
    if a > 2 || sep != ' ' && !sep.is_alphabetic() {
        return None;
    }
    let mut i = a;
    while matches!(h.get(i), Some(' ' | 's' | 't' | 'n' | 'd' | 'r' | 'h')) && i < a + 3 && h.get(i) != Some(&' ') {
        i += 1;
    }
    i += usize::from(h.get(i) == Some(&' '));
    let word: String = h[i.min(h.len())..].iter().take_while(|c| c.is_alphabetic()).collect();
    if word.len() < 3 || !MONTHS.iter().any(|m| word.to_lowercase().starts_with(m)) {
        return None;
    }
    i += word.chars().count();
    while matches!(h.get(i), Some(' ' | ',' | '.')) {
        i += 1;
    }
    let y = run(i);
    (y == 4).then_some(i + y)
}
/// Length and kind of something sensitive that starts exactly here.
fn sensitive(h: &[char], kinds: &[SensitiveKind], before: Option<char>) -> Option<(SensitiveKind, usize)> {
    use SensitiveKind::*;
    let has = |k| kinds.contains(&k);
    let first = *h.first()?;
    let inside = before.is_some_and(char::is_alphanumeric);
    if inside && !matches!(first, '+' | '(') {
        return None;
    }
    if has(Web) {
        let start: String = h.iter().take(8).collect::<String>().to_lowercase();
        if ["http://", "https://", "www."].iter().any(|p| start.starts_with(p)) {
            let n = h
                .iter()
                .take_while(|c| !c.is_whitespace() && !matches!(c, '<' | '>' | '"' | '”' | ')'))
                .count();
            let n = n - h[..n].iter().rev().take_while(|c| matches!(c, '.' | ',' | ';')).count();
            return (n > 6).then_some((Web, n));
        }
    }
    if has(Email) && (first.is_alphanumeric() || first == '_') && before != Some('.') {
        let local = h
            .iter()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-'))
            .count();
        if h.get(local) == Some(&'@') {
            let host = h[local + 1..]
                .iter()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '-'))
                .count();
            let host = host
                - h[local + 1..local + 1 + host]
                    .iter()
                    .rev()
                    .take_while(|c| **c == '.' || **c == '-')
                    .count();
            if h[local + 1..local + 1 + host].contains(&'.') {
                return Some((Email, local + 1 + host));
            }
        }
    }
    if has(BankAccount) && first.is_ascii_uppercase() {
        let (mut s, mut best) = (String::new(), None);
        for (i, c) in h.iter().enumerate().take(44) {
            match c {
                ' ' => continue,
                c if c.is_ascii_uppercase() || c.is_ascii_digit() => s.push(*c),
                _ => break,
            }
            if iban(&s) && !h.get(i + 1).is_some_and(|c| c.is_alphanumeric()) {
                best = Some(i + 1);
            }
        }
        if let Some(n) = best {
            return Some((BankAccount, n));
        }
    }
    let shape = |mask: &str| {
        let m: Vec<char> = mask.chars().collect();
        h.len() >= m.len()
            && h.iter().zip(&m).all(|(c, m)| match m {
                '#' => digit(*c).is_some(),
                '@' => c.is_ascii_uppercase(),
                m => c == m,
            })
            && !h.get(m.len()).is_some_and(|c| c.is_alphanumeric())
    };
    if has(Identity) {
        for m in ["###-##-####", "@@######@", "@@ ## ## ## @"] {
            if shape(m) {
                return Some((Identity, m.chars().count()));
            }
        }
    }
    if has(Date) {
        if let Some(n) = date(h).filter(|n| !h.get(*n).is_some_and(|c| c.is_alphanumeric())) {
            return Some((Date, n));
        }
    }
    if !(has(Card) || has(Phone)) || digit(first).is_none() && !matches!(first, '+' | '(') {
        return None;
    }
    // A number with its usual separators, at most two of them in a row.
    let (mut d, mut end, mut gap, mut plain) = (vec![], 0, 0, true);
    for (i, c) in h.iter().enumerate().take(40) {
        if let Some(v) = digit(*c) {
            d.push(v);
            end = i + 1;
            gap = 0;
        } else if matches!(
            c,
            ' ' | '-' | '.' | '(' | ')' | '/' | '\u{A0}' | '\u{2011}' | '\u{2013}'
        ) || i == 0 && *c == '+'
        {
            gap += 1;
            plain &= matches!(c, ' ' | '-');
            if gap > 2 {
                break;
            }
        } else {
            break;
        }
    }
    if h.get(end).is_some_and(|c| c.is_alphabetic()) {
        return None;
    }
    if has(Card) && plain && first != '+' && (13..=19).contains(&d.len()) && luhn(&d) {
        return Some((Card, end));
    }
    let grouped = h[..end].iter().any(|c| digit(*c).is_none());
    let phone = (7..=15).contains(&d.len())
        && (matches!(first, '+' | '(') || d[0] == 0 && d.len() >= 9 || grouped && d.len() >= 8);
    // Amounts and dates look similar but have other separators.
    let amount = h[..end].contains(&'/') || date(h).is_some();
    (has(Phone) && phone && !amount).then_some((Phone, end))
}

/// Suggests text to redact, for a person to review. `#` in a term stands for any digit.
pub fn find(
    source: &[u8],
    password: Option<&str>,
    kinds: &[SensitiveKind],
    terms: &[String],
) -> Result<Vec<SensitiveHit>> {
    let v = Pdfium::get()?.open(source.to_vec(), password)?;
    let mut out = vec![];
    for page in 0..v.pages {
        let t = v.text(page)?;
        let flow = t.flow();
        let h: Vec<char> = flow.iter().map(|c| c.0).collect();
        let mut add = |kind, r: std::ops::Range<usize>| {
            let (areas, context) = t.place(&flow, r.clone());
            out.push(SensitiveHit {
                kind,
                text: h[r].iter().collect(),
                page,
                areas,
                context,
            });
        };
        for term in terms.iter().map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")) {
            let m: Vec<char> = term.chars().flat_map(char::to_lowercase).collect();
            if m.len() < 2 {
                continue;
            }
            let mut i = 0;
            while i + m.len() <= h.len() {
                let hit = h[i..].iter().zip(&m).all(|(c, m)| {
                    if *m == '#' {
                        digit(*c).is_some()
                    } else {
                        c.to_lowercase().next() == Some(*m)
                    }
                });
                if hit {
                    add(SensitiveKind::Term, i..i + m.len());
                }
                i += if hit { m.len() } else { 1 };
            }
        }
        let mut i = 0;
        while i < h.len() {
            match sensitive(&h[i..], kinds, i.checked_sub(1).map(|k| h[k])) {
                Some((kind, n)) => {
                    add(kind, i..i + n);
                    i += n;
                }
                None => i += 1,
            }
        }
        if out.len() > 50_000 {
            return Err(FfError::invalid(
                "there are too many matches; choose fewer kinds or a longer word",
            ));
        }
    }
    Ok(out)
}

/// Searches raw bytes, every decoded stream and every string, in common encodings.
pub fn contains(d: &Doc, raw: &[u8], terms: &[String]) -> bool {
    let needles: Vec<Vec<u8>> = terms
        .iter()
        .filter(|t| t.trim().len() > 1)
        .flat_map(|t| {
            [
                t.as_bytes().to_vec(),
                t.encode_utf16().flat_map(u16::to_be_bytes).collect(),
                t.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                t.bytes().map(|b| format!("{b:02X}")).collect::<String>().into_bytes(),
            ]
        })
        .collect();
    if needles.is_empty() {
        return false;
    }
    let hit = |b: &[u8]| needles.iter().any(|n| b.windows(n.len()).any(|w| w == n.as_slice()));
    fn strings(o: &Object, hit: &dyn Fn(&[u8]) -> bool) -> bool {
        match o {
            Object::String(b, _) | Object::Name(b) => hit(b),
            Object::Array(a) => a.iter().any(|o| strings(o, hit)),
            Object::Dictionary(d) => d.iter().any(|(_, o)| strings(o, hit)),
            Object::Stream(s) => s.dict.iter().any(|(_, o)| strings(o, hit)),
            _ => false,
        }
    }
    hit(raw)
        || d.d
            .objects
            .values()
            .any(|o| strings(o, &hit) || matches!(o, Object::Stream(s) if d.stream_data(s).is_ok_and(|b| hit(&b))))
}

/// Parts that must never survive a redacted copy.
const SHARED_CLEAN: [ff_core::CleanPart; 13] = [
    ff_core::CleanPart::Details,
    ff_core::CleanPart::PictureDetails,
    ff_core::CleanPart::Attachments,
    ff_core::CleanPart::Comments,
    ff_core::CleanPart::Forms,
    ff_core::CleanPart::Scripts,
    ff_core::CleanPart::Thumbnails,
    ff_core::CleanPart::HiddenLayers,
    ff_core::CleanPart::HiddenText,
    ff_core::CleanPart::OutsidePage,
    ff_core::CleanPart::Signatures,
    ff_core::CleanPart::EarlierVersions,
    ff_core::CleanPart::Covered,
];

/// Removes active actions, attachments and identifying metadata, keeping the visible pages.
pub fn sanitise(doc: &mut Doc) -> Result<()> {
    crate::clean::clean(doc, &crate::clean::USUAL)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sensitive_text_is_told_from_ordinary_numbers() {
        use SensitiveKind::*;
        let all = [Email, Phone, Card, BankAccount, Identity, Date, Web];
        let first = |s: &str| {
            let h: Vec<char> = s.chars().collect();
            (0..h.len()).find_map(|i| {
                sensitive(&h[i..], &all, i.checked_sub(1).map(|k| h[k]))
                    .map(|(k, n)| (k, h[i..i + n].iter().collect::<String>()))
            })
        };
        for (text, kind, hit) in [
            (
                "Write to ada.lee+x@mail.example.org.",
                Email,
                "ada.lee+x@mail.example.org",
            ),
            ("Call +353 1 555 0100, or", Phone, "+353 1 555 0100"),
            ("Call (01) 555-0100 now", Phone, "(01) 555-0100"),
            ("ফোন ০১৭১২৩৪৫৬৭৮।", Phone, "০১৭১২৩৪৫৬৭৮"),
            ("Card 4111 1111 1111 1111 expires", Card, "4111 1111 1111 1111"),
            (
                "Account GB29 NWBK 6016 1331 9268 19 at",
                BankAccount,
                "GB29 NWBK 6016 1331 9268 19",
            ),
            ("Number 078-05-1120 was", Identity, "078-05-1120"),
            ("Born 31/01/1986.", Date, "31/01/1986"),
            ("Born on 3rd March 1986 in", Date, "3rd March 1986"),
            ("On 2026-02-28, we", Date, "2026-02-28"),
            ("See https://example.org/a?b=1, then", Web, "https://example.org/a?b=1"),
        ] {
            assert_eq!(first(text), Some((kind, hit.to_string())), "{text}");
        }
        for text in [
            "1,250.00 EUR",
            "Page 12 of 40",
            "4111 1111 1111 1112 is not a card but long 9",
            "GB30NWBK60161331926819",
            "version 1.2.3",
            "room 1024",
        ] {
            assert!(
                !matches!(
                    first(text),
                    Some((Email | BankAccount | Identity | Date | Web | Card, _))
                ),
                "{text}"
            );
        }
        assert!(first("1,250.00 EUR").is_none() && first("room 1024").is_none());
    }
}
