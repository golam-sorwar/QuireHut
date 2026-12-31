//! Notes share the Markdown publisher. Read the finished media and the Word
//! drawing separately: a correct picture can still be in a sideways box.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ff_convert::{
    markdown::{registry::Registry, web, word},
    markup::{self, Beside},
    words,
};
use ff_core::{MarkdownOptions, Warning};
use image::{
    codecs::{gif::GifEncoder, jpeg::JpegEncoder, png::PngEncoder, webp::WebPEncoder},
    AnimationDecoder, Frame, ImageEncoder, Rgb, RgbImage, Rgba, RgbaImage,
};
use std::io::{Cursor, Read};

const PAPER: [f64; 3] = [595., 842., 56.];

fn photo(kind: &str, turn: u8) -> Vec<u8> {
    let pixels = RgbImage::from_fn(32, 16, |x, _| if x < 16 { Rgb([255, 0, 0]) } else { Rgb([0, 0, 255]) });
    // Camera make, orientation and a GPS directory with a latitude reference.
    let mut exif = b"MM\0*\0\0\0\x08\0\x03".to_vec();
    exif.extend(b"\x01\x0f\0\x02\0\0\0\x04Cam\0");
    exif.extend(b"\x01\x12\0\x03\0\0\0\x01");
    exif.extend([0, turn, 0, 0]);
    exif.extend(b"\x88\x25\0\x04\0\0\0\x01\0\0\0\x32\0\0\0\0");
    exif.extend(b"\0\x01\0\x01\0\x02\0\0\0\x02N\0\0\0\0\0\0\0");
    let mut data = vec![];
    fn write(mut encoder: impl ImageEncoder, exif: Vec<u8>, pixels: &RgbImage) {
        encoder.set_exif_metadata(exif).unwrap();
        encoder
            .write_image(pixels, 32, 16, image::ExtendedColorType::Rgb8)
            .unwrap();
    }
    match kind {
        "jpeg" => write(JpegEncoder::new(&mut data), exif, &pixels),
        "png" => write(PngEncoder::new(&mut data), exif, &pixels),
        "webp" => write(WebPEncoder::new_lossless(&mut data), exif, &pixels),
        _ => unreachable!(),
    }
    assert!(ff_imaging::metadata::has_gps(
        &ff_imaging::metadata::raw_exif(&data).unwrap()
    ));
    data
}

fn docx(text: &str, files: &mut Beside) -> (Vec<u8>, Vec<Warning>) {
    let options = MarkdownOptions::default();
    let doc = markup::read_markdown(text.as_bytes(), &options).unwrap();
    word::to_docx(&doc, PAPER, &options, files, &Registry::standard()).unwrap()
}

fn parts(bytes: &[u8]) -> (String, Vec<Vec<u8>>) {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    let mut images = vec![];
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        if entry.name().unwrap().starts_with("word/media/") {
            let mut data = vec![];
            entry.read_to_end(&mut data).unwrap();
            images.push(data);
        }
    }
    (xml, images)
}

fn upright(bytes: &[u8], turn: u8) {
    let pixels = image::load_from_memory(bytes).unwrap().to_rgb8();
    assert_eq!(pixels.dimensions(), (16, 32));
    let red = if turn == 6 { 0 } else { 2 };
    assert!(pixels.get_pixel(8, 5)[red] > 230);
    assert!(pixels.get_pixel(8, 25)[2 - red] > 230);
    assert!(ff_imaging::metadata::raw_exif(bytes).is_none());
}

#[test]
fn word_places_upright_pixels_in_an_upright_box_for_files_and_embedded_photos() {
    for (kind, turn) in [("jpeg", 6), ("png", 8), ("webp", 6)] {
        let original = photo(kind, turn);
        let mut files = Beside::default();
        files.files.push(("shot".into(), original.clone()));
        let source = format!(
            "![one](shot)\n\n![two](data:image/{kind};base64,{})\n",
            STANDARD.encode(&original)
        );
        let (bytes, _) = docx(&source, &mut files);
        let (xml, images) = parts(&bytes);
        assert_eq!(images.len(), 1);
        upright(&images[0], turn);
        let doc = roxmltree::Document::parse(&xml).unwrap();
        let boxes: Vec<_> = doc.descendants().filter(|n| n.tag_name().name() == "extent").collect();
        assert_eq!(boxes.len(), 2);
        for frame in boxes {
            assert_eq!(
                (frame.attribute("cx"), frame.attribute("cy")),
                (Some("152400"), Some("304800"))
            );
        }
        assert_eq!(files.files[0].1, original);
    }
}

#[test]
fn the_word_editor_cleans_new_pictures_and_leaves_existing_parts_alone() {
    let mut review = words::read(None).unwrap();
    review.blocks.push(words::Block {
        picture: Some(words::picture::Picture {
            data: STANDARD.encode(photo("png", 6)),
            width: 120,
            description: "Card".into(),
            ..Default::default()
        }),
        ..Default::default()
    });
    let bytes = words::write(None, &review, true).unwrap();
    let (_, images) = parts(&bytes);
    upright(&images[0], 6);
    // An older document can contain an original picture with its own metadata.
    let original = photo("png", 1);
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut entries = vec![];
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut data = vec![];
        entry.read_to_end(&mut data).unwrap();
        let name = entry.name().unwrap().into_owned();
        if name.starts_with("word/media/") {
            data = original.clone();
        }
        entries.push((name, data));
    }
    let bytes = ff_convert::ooxml::package(&entries).unwrap();
    let mut reopened = words::read(Some(&bytes)).unwrap();
    reopened.blocks.push(words::Block {
        picture: Some(words::picture::prepare(&photo("jpeg", 8)).unwrap()),
        ..Default::default()
    });
    let copy = words::write(Some(&bytes), &reopened, true).unwrap();
    let (_, next) = parts(&copy);
    assert_eq!(next.len(), 2);
    assert_eq!(next[0], original);
    upright(&next[1], 8);
}

#[test]
fn a_word_copy_of_a_pdf_keeps_the_photo_but_not_a_second_picture_after_it() {
    use ff_convert::layout::{Block, PageLayout, Zone};
    use ff_convert::scene::{Media, Placed};
    let mut data = photo("jpeg", 1);
    let pixels = image::load_from_memory(&data).unwrap();
    data.extend(photo("jpeg", 6));
    let page = PageLayout {
        width: 595.,
        height: 842.,
        blocks: vec![Block::Picture {
            picture: Placed {
                area: ff_core::Area {
                    x: 60.,
                    y: 60.,
                    w: 160.,
                    h: 80.,
                },
                media: Media { data, ext: "jpeg" }.into(),
                drawn: false,
                at: None,
            },
            figure: false,
        }],
        zones: vec![Zone {
            columns: vec![(60., 535.)],
            counts: vec![1],
        }],
        ..Default::default()
    };
    let doc = ff_convert::word::flowing(&[page], &mut |_| unreachable!()).unwrap();
    let (_, images) = parts(&doc.bytes);
    assert_eq!(images.len(), 1);
    assert!(!images[0].windows(4).any(|w| w == b"Exif"));
    assert_eq!(image::load_from_memory(&images[0]).unwrap(), pixels);
}

#[test]
fn the_web_page_and_bundle_clean_both_kinds_of_picture_but_keep_attachments() {
    let options = MarkdownOptions::default();
    for kind in ["jpeg", "png", "webp"] {
        let data = photo(kind, 1);
        let address = format!("data:image/{kind};base64,{}", STANDARD.encode(&data));
        let text = format!(
            "![file](photo.{kind}) ![inline]({address}) [list](list.txt)\n\n<img src=\"{address}\" alt=\"HTML\">\n"
        );
        let doc = markup::read_markdown(text.as_bytes(), &options).unwrap();
        let mut beside = Beside::default();
        beside.files.push((format!("photo.{kind}"), data.clone()));
        beside.files.push(("list.txt".into(), b"list".to_vec()));
        let (page, warnings) = web::to_html_files(&doc, "note", &options, &mut beside).unwrap();
        assert!(warnings
            .iter()
            .any(|w| w.code == "md-links-dropped" && w.detail.contains("list.txt")));
        assert_eq!(page.len(), 2);
        assert_eq!(String::from_utf8_lossy(&page[0].1).matches(&page[1].0).count(), 3);
        let (bundle, warnings) = web::to_bundle(&doc, "note", &beside).unwrap();
        assert!(warnings.is_empty());
        assert_eq!(bundle.len(), 4);
        assert_eq!(bundle[3].1, b"list");
        assert!(!String::from_utf8_lossy(&bundle[0].1).contains("data:image/"));
        for (_, image) in [&page[1], &bundle[1], &bundle[2]] {
            assert!(ff_imaging::metadata::raw_exif(image).is_none());
            assert_eq!(
                image::load_from_memory(image).unwrap(),
                image::load_from_memory(&data).unwrap()
            );
        }
        assert_eq!(beside.files[0].1, data);
    }
}

#[test]
fn still_exports_warn_about_motion_and_the_web_page_keeps_both_frames() {
    let mut gif = vec![];
    {
        let mut encoder = GifEncoder::new(&mut gif);
        for color in [[255, 0, 0, 255], [0, 255, 0, 255]] {
            encoder
                .encode_frame(Frame::new(RgbaImage::from_pixel(16, 8, Rgba(color))))
                .unwrap();
        }
    }
    let mut files = Beside::default();
    files.files.push(("moving.gif".into(), gif));
    let text = "![two frames](moving.gif)\n\n[Recording](audio.wav)\n";
    let (bytes, word) = docx(text, &mut files);
    let (_, pictures) = parts(&bytes);
    assert_eq!(
        image::load_from_memory(&pictures[0])
            .unwrap()
            .to_rgb8()
            .get_pixel(0, 0)
            .0,
        [255, 0, 0]
    );
    let options = MarkdownOptions::default();
    let (_, pdf) = markup::markdown_to_pdf(text.as_bytes(), PAPER, &options, &mut files).unwrap();
    for warnings in [word, pdf] {
        assert_eq!(warnings.iter().filter(|w| w.code == "first-frame-only").count(), 1);
        assert!(warnings
            .iter()
            .any(|w| w.code == "md-links-dropped" && w.detail.contains("audio.wav")));
    }
    let doc = markup::read_markdown(text.as_bytes(), &options).unwrap();
    let (page, warnings) = web::to_html_files(&doc, "note", &options, &mut files).unwrap();
    assert!(!warnings.iter().any(|w| w.code == "first-frame-only"));
    let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(&page[1].1)).unwrap();
    assert_eq!(decoder.into_frames().collect_frames().unwrap().len(), 2);
}
