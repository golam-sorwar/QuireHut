//! What the picture editor offers beyond the basics, judged by the pixels it makes.
use ff_core::*;
use ff_imaging::{apply, decode, decode::decode, geometry, mask, overlay, solve, Encoded, Picture};
use image::{DynamicImage, GrayImage, Luma, Rgb, RgbImage, Rgba, RgbaImage};
use std::io::Cursor;

fn save(img: impl Into<DynamicImage>, f: image::ImageFormat) -> Vec<u8> {
    let mut c = Cursor::new(vec![]);
    img.into().write_to(&mut c, f).unwrap();
    c.into_inner()
}
fn png(img: impl Into<DynamicImage>) -> Vec<u8> {
    save(img, image::ImageFormat::Png)
}
fn op(json: &str) -> Operation {
    serde_json::from_str(json).unwrap()
}
fn run(src: &[u8], json: &[&str]) -> Result<Encoded> {
    let mut p = decode(src, None)?;
    let (last, rest) = json.split_last().unwrap();
    for o in rest {
        apply(&mut p, &op(o))?;
    }
    solve::encode(p, src, &op(last), &|| false)
}
fn pixels(b: &[u8]) -> RgbaImage {
    decode(b, None).unwrap().frames[0].image.to_rgba8()
}
fn made(f: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/made/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
const PNG: &str = r#"{"op":"encode","format":"png"}"#;

/// The example of the specification, measured on what is really in the files.
#[test]
fn a_phone_photo_fits_a_square_with_exact_borders() {
    let photo = png(RgbImage::from_fn(4032, 3024, |x, y| {
        Rgb([(x / 16) as u8, (y / 12) as u8, 200])
    }));
    let fit = pixels(
        &run(
            &photo,
            &[r#"{"op":"resize","width":600,"height":600,"mode":"fit"}"#, PNG],
        )
        .unwrap()
        .bytes,
    );
    assert_eq!(fit.dimensions(), (600, 450));
    let pad = |more: &str| {
        let o = format!(r##"{{"op":"resize","width":600,"height":600,"mode":"pad","background":"#ff0000"{more}}}"##);
        pixels(&run(&photo, &[&o, PNG]).unwrap().bytes)
    };
    let border = |i: &RgbaImage| {
        let rows: Vec<bool> = (0..600)
            .map(|y| (0..600).all(|x| i.get_pixel(x, y).0 == [255, 0, 0, 255]))
            .collect();
        let top = rows.iter().take_while(|r| **r).count();
        let bottom = rows.iter().rev().take_while(|r| **r).count();
        assert!(rows[top..600 - bottom].iter().all(|r| !r));
        (top, bottom)
    };
    let i = pad("");
    assert_eq!((i.dimensions(), border(&i)), ((600, 600), (75, 75)));
    for (x, y) in [(0, 0), (599, 449), (300, 225)] {
        assert_eq!(
            i.get_pixel(x, y + 75),
            fit.get_pixel(x, y),
            "the picture itself is the same"
        );
    }
    assert_eq!(border(&pad(r#","anchor":"top""#)), (0, 150));
    assert_eq!(border(&pad(r#","anchor":"bottom-right""#)), (150, 0));
    // Cover trims 252 source pixels per side: the first column shown is column 504.
    let o = r#"{"op":"resize","width":600,"height":600,"mode":"cover"}"#;
    let c = pixels(&run(&photo, &[o, PNG]).unwrap().bytes);
    assert_eq!(c.dimensions(), (600, 600));
    assert!(
        c.get_pixel(0, 300)[0].abs_diff((504u32 / 16) as u8) <= 1
            && c.get_pixel(599, 300)[0].abs_diff((3528u32 / 16) as u8) <= 1
    );
}

#[test]
fn small_pictures_are_not_enlarged_unless_asked() {
    let small = png(RgbImage::from_pixel(300, 200, Rgb([10, 20, 30])));
    let size = |mode: &str, keep: bool| {
        let o = format!(r#"{{"op":"resize","width":600,"height":600,"mode":"{mode}","neverUpscale":{keep}}}"#);
        let e = run(&small, &[&o, PNG]).unwrap();
        let i = pixels(&e.bytes);
        let shown = i.pixels().filter(|p| p[3] == 255).count();
        (
            i.dimensions(),
            shown,
            e.facts.warnings.iter().any(|w| w.code == "upscaled"),
        )
    };
    assert_eq!(size("fit", true), ((300, 200), 60_000, false));
    assert_eq!(size("pad", true), ((600, 600), 60_000, false));
    assert_eq!(size("cover", true), ((200, 200), 40_000, false));
    assert_eq!(size("fit", false), ((600, 400), 240_000, true));
}

#[test]
fn a_curve_maps_tones_smoothly_and_channels_apart() {
    let ramp = png(RgbImage::from_fn(256, 2, |x, _| Rgb([x as u8; 3])));
    let adjust =
        |s: &str| run(&ramp, &[&format!(r#"{{"op":"adjust","settings":{{{s}}}}}"#), PNG]).map(|e| pixels(&e.bytes));
    let same = adjust(r#""curve":[{"x":0,"y":0},{"x":1,"y":1}]"#).unwrap();
    assert!((0..256).all(|x| same.get_pixel(x, 0)[1].abs_diff(x as u8) <= 1));
    let i = adjust(r#""curve":[{"x":0,"y":0},{"x":0.25,"y":0.1},{"x":0.75,"y":0.9},{"x":1,"y":1}]"#).unwrap();
    let v: Vec<u8> = (0..256).map(|x| i.get_pixel(x, 0)[0]).collect();
    assert!(v.windows(2).all(|w| w[0] <= w[1]), "tones never change places");
    assert!(v[64].abs_diff(26) <= 1 && v[191].abs_diff(229) <= 2 && v[0] == 0 && v[255] == 255);
    let red = adjust(r#""curveRed":[{"x":0,"y":1},{"x":1,"y":0}]"#).unwrap();
    assert_eq!(red.get_pixel(255, 0).0, [0, 255, 255, 255]);
    assert_eq!(red.get_pixel(0, 0).0, [255, 0, 0, 255]);
    for bad in [
        r#""curve":[{"x":0.5,"y":0},{"x":0.2,"y":1}]"#,
        r#""curve":[{"x":0,"y":0},{"x":1,"y":2}]"#,
    ] {
        assert!(adjust(bad).is_err());
    }
}

#[test]
fn adjust_matches_byte_for_byte_across_sizes_depths_and_transparency() {
    fn pic(img: DynamicImage) -> Picture {
        Picture {
            frames: vec![ff_imaging::Frame {
                image: img,
                delay_ms: 0,
            }],
            icc: None,
            hdr: None,
            exif: None,
            ppi: None,
            source_format: "png".into(),
            orientation: 1,
            plays: 0,
            touched: false,
            policy: MetadataPolicy::default(),
            warnings: vec![],
        }
    }
    fn settings() -> Adjust {
        Adjust {
            exposure: 0.3,
            brightness: 10.0,
            contrast: 15.0,
            saturation: -20.0,
            vibrance: 10.0,
            temperature: 12.0,
            tint: -8.0,
            gamma: Some(1.1),
            curve: vec![
                Point { x: 0.0, y: 0.0 },
                Point { x: 0.3, y: 0.2 },
                Point { x: 0.7, y: 0.85 },
                Point { x: 1.0, y: 1.0 },
            ],
            ..Adjust::default()
        }
    }

    // 8-bit RGBA with transparency: small (sequential) vs large (parallel).
    let small8 = RgbaImage::from_fn(100, 100, |x, y| {
        Rgba([x as u8, y as u8, (x + y) as u8, if (x + y) % 5 == 0 { 80 } else { 255 }])
    });
    let mut seq = pic(DynamicImage::ImageRgba8(small8.clone()));
    ff_imaging::adjust::adjust(&mut seq, &settings()).unwrap();
    let seq8 = seq.frames[0].image.to_rgba8();

    let big8 = RgbaImage::from_fn(1000, 500, |x, y| *small8.get_pixel(x % 100, y % 100));
    let mut par = pic(DynamicImage::ImageRgba8(big8));
    ff_imaging::adjust::adjust(&mut par, &settings()).unwrap();
    let par8 = par.frames[0].image.to_rgba8();
    for y in 0..500 {
        for x in 0..1000 {
            assert_eq!(par8.get_pixel(x, y), seq8.get_pixel(x % 100, y % 100), "8-bit {x},{y}");
        }
    }

    // 16-bit RGBA with transparency.
    let small16: image::ImageBuffer<image::Rgba<u16>, Vec<u16>> = image::ImageBuffer::from_fn(100, 100, |x, y| {
        image::Rgba([
            x as u16 * 257,
            y as u16 * 300,
            (x + y) as u16 * 200,
            if (x + y) % 7 == 0 { 2000 } else { 65535 },
        ])
    });
    let mut seq16pic = pic(DynamicImage::ImageRgba16(small16.clone()));
    ff_imaging::adjust::adjust(&mut seq16pic, &settings()).unwrap();
    let seq16 = seq16pic.frames[0].image.to_rgba16();
    let big16: image::ImageBuffer<image::Rgba<u16>, Vec<u16>> =
        image::ImageBuffer::from_fn(1000, 500, |x, y| *small16.get_pixel(x % 100, y % 100));
    let mut par16pic = pic(DynamicImage::ImageRgba16(big16));
    ff_imaging::adjust::adjust(&mut par16pic, &settings()).unwrap();
    let par16 = par16pic.frames[0].image.to_rgba16();
    for y in 0..500 {
        for x in 0..1000 {
            assert_eq!(
                par16.get_pixel(x, y),
                seq16.get_pixel(x % 100, y % 100),
                "16-bit {x},{y}"
            );
        }
    }

    // zip path (denoise/blur/sharpen) stays byte-equal away from the extra edge row.
    let narrow = RgbaImage::from_fn(1000, 499, |x, y| *small8.get_pixel(x % 100, y % 100));
    let mut seqf = pic(DynamicImage::ImageRgba8(narrow));
    let filter = Adjust {
        blur: 2.0,
        sharpen: 10.0,
        denoise: 5.0,
        ..Adjust::default()
    };
    ff_imaging::adjust::adjust(&mut seqf, &filter).unwrap();
    let seqf8 = seqf.frames[0].image.to_rgba8();
    let tall = RgbaImage::from_fn(1000, 500, |x, y| *small8.get_pixel(x % 100, y % 100));
    let mut parf = pic(DynamicImage::ImageRgba8(tall));
    ff_imaging::adjust::adjust(&mut parf, &filter).unwrap();
    let parf8 = parf.frames[0].image.to_rgba8();
    for y in 0..490 {
        for x in 0..1000 {
            assert_eq!(parf8.get_pixel(x, y), seqf8.get_pixel(x, y), "zip 8-bit {x},{y}");
        }
    }

    // One pixel stays on one core and keeps its value stable.
    let mut one = pic(DynamicImage::ImageRgba8(RgbaImage::from_pixel(
        1,
        1,
        Rgba([120, 80, 200, 90]),
    )));
    let one_settings = Adjust {
        brightness: 20.0,
        ..Adjust::default()
    };
    ff_imaging::adjust::adjust(&mut one, &one_settings).unwrap();
    let out = *one.frames[0].image.to_rgba8().get_pixel(0, 0);
    let mut again = pic(DynamicImage::ImageRgba8(RgbaImage::from_pixel(
        1,
        1,
        Rgba([120, 80, 200, 90]),
    )));
    ff_imaging::adjust::adjust(&mut again, &one_settings).unwrap();
    assert_eq!(again.frames[0].image.to_rgba8().get_pixel(0, 0), &out);
    assert_eq!(out[3], 90);
    assert_eq!((one.frames[0].image.width(), one.frames[0].image.height()), (1, 1));
}

#[test]
fn new_adjust_controls_cover_ranges_depths_and_grey() {
    fn pic(img: DynamicImage) -> Picture {
        Picture {
            frames: vec![ff_imaging::Frame {
                image: img,
                delay_ms: 0,
            }],
            icc: None,
            hdr: None,
            exif: None,
            ppi: None,
            source_format: "png".into(),
            orientation: 1,
            plays: 0,
            touched: false,
            policy: MetadataPolicy::default(),
            warnings: vec![],
        }
    }
    fn rgba(px: Rgba<u8>) -> Picture {
        pic(DynamicImage::ImageRgba8(RgbaImage::from_pixel(64, 64, px)))
    }
    fn grey16(v: u16, a: u16) -> Picture {
        pic(DynamicImage::ImageRgba16(image::ImageBuffer::from_pixel(
            64,
            64,
            image::Rgba([v, v, v, a]),
        )))
    }
    let base = Rgba([120, 120, 120, 200]);
    let fields: &[(&str, f32, f32)] = &[
        ("highlights", -100.0, 100.0),
        ("shadows", -100.0, 100.0),
        ("whites", -100.0, 100.0),
        ("blacks", -100.0, 100.0),
        ("clarity", -100.0, 100.0),
        ("vignette", -100.0, 100.0),
        ("fade", 0.0, 100.0),
        ("grain", 0.0, 100.0),
    ];

    // zero is byte-for-byte the old result
    let mut z = rgba(base);
    let zero = Adjust {
        highlights: 0.0,
        shadows: 0.0,
        whites: 0.0,
        blacks: 0.0,
        clarity: 0.0,
        vignette: 0.0,
        fade: 0.0,
        grain: 0.0,
        ..Adjust::default()
    };
    ff_imaging::adjust::adjust(&mut z, &zero).unwrap();
    let mut d = rgba(base);
    ff_imaging::adjust::adjust(&mut d, &Adjust::default()).unwrap();
    assert_eq!(
        z.frames[0].image.to_rgba8().as_raw(),
        d.frames[0].image.to_rgba8().as_raw()
    );

    for &(name, lo, hi) in fields {
        for &val in &[lo, hi] {
            let mut p8 = rgba(base);
            let mut a = Adjust::default();
            match name {
                "highlights" => a.highlights = val,
                "shadows" => a.shadows = val,
                "whites" => a.whites = val,
                "blacks" => a.blacks = val,
                "clarity" => a.clarity = val,
                "vignette" => a.vignette = val,
                "fade" => a.fade = val,
                "grain" => a.grain = val,
                _ => unreachable!(),
            }
            ff_imaging::adjust::adjust(&mut p8, &a).unwrap();
            let out = p8.frames[0].image.to_rgba8();
            for px in out.pixels() {
                // grey stays grey and alpha preserved
                assert!(
                    px[0].abs_diff(px[1]) <= 2 && px[1].abs_diff(px[2]) <= 2,
                    "{name} {val} not grey: {:?}",
                    px.0
                );
                assert_eq!(px[3], 200, "{name} {val} alpha changed");
            }

            // 16-bit + transparency
            let mut p16 = grey16(30000, 1000);
            ff_imaging::adjust::adjust(&mut p16, &a).unwrap();
            let out16 = p16.frames[0].image.to_rgba16();
            let px = out16.get_pixel(32, 32);
            assert!(
                px[0].abs_diff(px[1]) <= 256 && px[1].abs_diff(px[2]) <= 256,
                "{name} {val} 16-bit not grey: {:?}",
                px.0
            );
            assert_eq!(px[3], 1000, "{name} {val} 16-bit alpha changed");
        }
    }

    // grain is deterministic for the same picture
    let mut g1 = rgba(Rgba([100, 140, 180, 255]));
    let mut g2 = rgba(Rgba([100, 140, 180, 255]));
    let gs = Adjust {
        grain: 50.0,
        ..Adjust::default()
    };
    ff_imaging::adjust::adjust(&mut g1, &gs).unwrap();
    ff_imaging::adjust::adjust(&mut g2, &gs).unwrap();
    assert_eq!(
        g1.frames[0].image.to_rgba8().as_raw(),
        g2.frames[0].image.to_rgba8().as_raw()
    );
}

#[test]
fn new_adjust_controls_reject_wrong_numbers() {
    fn pic() -> Picture {
        Picture {
            frames: vec![ff_imaging::Frame {
                image: DynamicImage::ImageRgba8(RgbaImage::from_pixel(4, 4, Rgba([0, 0, 0, 255]))),
                delay_ms: 0,
            }],
            icc: None,
            hdr: None,
            exif: None,
            ppi: None,
            source_format: "png".into(),
            orientation: 1,
            plays: 0,
            touched: false,
            policy: MetadataPolicy::default(),
            warnings: vec![],
        }
    }
    let bad = [
        Adjust {
            highlights: 101.0,
            ..Adjust::default()
        },
        Adjust {
            shadows: -101.0,
            ..Adjust::default()
        },
        Adjust {
            whites: 101.0,
            ..Adjust::default()
        },
        Adjust {
            blacks: -101.0,
            ..Adjust::default()
        },
        Adjust {
            clarity: 101.0,
            ..Adjust::default()
        },
        Adjust {
            vignette: 101.0,
            ..Adjust::default()
        },
        Adjust {
            fade: -1.0,
            ..Adjust::default()
        },
        Adjust {
            grain: -1.0,
            ..Adjust::default()
        },
        Adjust {
            fade: 101.0,
            ..Adjust::default()
        },
        Adjust {
            grain: 101.0,
            ..Adjust::default()
        },
        Adjust {
            highlights: f32::NAN,
            ..Adjust::default()
        },
        Adjust {
            clarity: f32::INFINITY,
            ..Adjust::default()
        },
    ];
    for a in &bad {
        assert!(ff_imaging::adjust::adjust(&mut pic(), a).is_err(), "accepted bad value");
    }
}

fn scene() -> (Picture, GrayImage) {
    // A disc on a plain wall, and a guess that is blurred and slightly too large.
    let inside = |x: u32, y: u32, r: f32| ((x as f32 - 200.0).powi(2) + (y as f32 - 150.0).powi(2)).sqrt() < r;
    let img = RgbImage::from_fn(400, 300, |x, y| {
        if inside(x, y, 80.0) {
            Rgb([40, 40, 50])
        } else {
            Rgb([220, 225, 230])
        }
    });
    let rough = GrayImage::from_fn(400, 300, |x, y| Luma([if inside(x, y, 86.0) { 255 } else { 0 }]));
    let rough = image::imageops::blur(&rough, 6.0);
    let small = image::imageops::resize(&rough, 100, 75, image::imageops::FilterType::Triangle);
    (decode(&png(img), None).unwrap(), small)
}

#[test]
fn the_edge_of_a_cut_out_follows_the_picture_and_the_settings() {
    let (p, guess) = scene();
    let grey = p.image().to_luma8();
    let share = |e: MaskEdge| {
        let m = mask::settle(p.image(), &guess, &e, &[]).unwrap();
        // How far the cut is from the real disc.
        let wrong: u64 = m
            .enumerate_pixels()
            .map(|(x, y, v)| {
                let real = if grey.get_pixel(x, y)[0] < 128 { 255 } else { 0u8 };
                v[0].abs_diff(real) as u64
            })
            .sum();
        let kept: u64 = m.pixels().map(|v| v[0] as u64).sum();
        let between = m.pixels().filter(|v| (10..245).contains(&v[0])).count();
        (wrong, kept, between)
    };
    let plain = share(MaskEdge::default());
    let fine = share(MaskEdge {
        fine: true,
        ..Default::default()
    });
    assert!(
        fine.0 * 3 < plain.0 * 2,
        "{} is not clearly closer than {}",
        fine.0,
        plain.0
    );
    let grow = |grow| {
        share(MaskEdge {
            grow,
            ..Default::default()
        })
        .1
    };
    assert!(grow(-60.0) < plain.1 && plain.1 < grow(60.0));
    let soft = |soft| {
        share(MaskEdge {
            soft,
            ..Default::default()
        })
        .2
    };
    assert!(soft(5.0) < plain.2 && plain.2 < soft(100.0));
    let e = MaskEdge {
        soft: 101.0,
        ..Default::default()
    };
    assert!(mask::settle(p.image(), &guess, &e, &[]).is_err());
}

#[test]
fn the_brush_brings_parts_back_and_takes_parts_away() {
    let (mut p, guess) = scene();
    let at = |x: f32, y: f32| Point { x, y };
    let strokes = [
        MaskStroke {
            keep: true,
            width: 0.1,
            points: vec![at(0.05, 0.1), at(0.3, 0.1)],
        },
        MaskStroke {
            keep: false,
            width: 0.1,
            points: vec![at(0.5, 0.5)],
        },
        // The last word counts where strokes cross.
        MaskStroke {
            keep: false,
            width: 0.05,
            points: vec![at(0.2, 0.0), at(0.2, 0.3)],
        },
    ];
    let m = mask::settle(p.image(), &guess, &MaskEdge::default(), &strokes).unwrap();
    let v = |x, y| m.get_pixel(x, y)[0];
    assert_eq!((v(40, 30), v(110, 30), v(200, 150), v(80, 30)), (255, 255, 0, 0));
    assert_eq!((v(230, 150), v(390, 290)), (255, 0));
    mask::cut(&mut p, &m, None).unwrap();
    let i = p.image().to_rgba8();
    assert_eq!(
        (i.get_pixel(40, 30).0, i.get_pixel(200, 150)[3]),
        ([220, 225, 230, 255], 0)
    );
    // The colour under a removed part is kept, so it can be brought back later.
    assert_eq!(&i.get_pixel(390, 290).0, &[220, 225, 230, 0]);
}

#[test]
fn another_picture_goes_over_or_behind() {
    let logo = decode(
        &png(RgbaImage::from_fn(100, 50, |x, _| {
            Rgba(if x < 50 { [255, 0, 0, 255] } else { [0, 255, 0, 0] })
        })),
        None,
    )
    .unwrap();
    let base = || decode(&png(RgbImage::from_pixel(400, 200, Rgb([255; 3]))), None).unwrap();
    let over = |o: &str| {
        let mut p = base();
        overlay::picture(&mut p, logo.image(), &op(o)).map(|_| p.image().to_rgba8())
    };
    let i = over(r#"{"op":"picture-overlay","input":1,"x":0.5,"y":0.5,"width":0.25,"opacity":0.5}"#).unwrap();
    // 100 × 50 pixels in the middle, of which the left half shows at half strength.
    assert_eq!(i.get_pixel(152, 100).0[0], 255);
    assert!(i.get_pixel(152, 100)[1].abs_diff(127) <= 1);
    for (x, y) in [(148, 100), (152, 70), (152, 130), (230, 100)] {
        assert_eq!(i.get_pixel(x, y).0, [255; 4], "{x},{y}");
    }
    // Green hidden under full transparency never bleeds into the edge.
    assert!(i.pixels().all(|p| p[0] == 255));
    let t = over(r#"{"op":"picture-overlay","input":1,"width":0.1,"tile":true}"#).unwrap();
    let red = |x0: u32| {
        t.enumerate_pixels()
            .filter(|(x, _, p)| (x0..x0 + 200).contains(x) && p[1] < 100)
            .count()
    };
    assert!(
        red(0) > 3000 && red(0).abs_diff(red(200)) < 800,
        "{} {}",
        red(0),
        red(200)
    );
    assert!(over(r#"{"op":"picture-overlay","input":1,"width":0.0}"#).is_err());

    let mut cut = base();
    cut.frames[0].image = DynamicImage::ImageRgba8(RgbaImage::from_fn(400, 200, |x, _| {
        Rgba([0, 0, 255, if x < 200 { 255 } else { 0 }])
    }));
    let wall = decode(
        &png(RgbImage::from_fn(300, 900, |_, y| {
            Rgb([if y < 450 { 10 } else { 90 }, 0, 0])
        })),
        None,
    )
    .unwrap();
    overlay::picture(
        &mut cut,
        wall.image(),
        &op(r#"{"op":"picture-overlay","input":1,"behind":true}"#),
    )
    .unwrap();
    let i = cut.image().to_rgba8();
    assert_eq!(i.get_pixel(100, 100).0, [0, 0, 255, 255]);
    assert_eq!(
        (i.get_pixel(300, 20).0, i.get_pixel(300, 180).0),
        ([10, 0, 0, 255], [90, 0, 0, 255])
    );
}

fn many_pages() -> Vec<u8> {
    use image::{codecs::tiff::TiffEncoder, ImageEncoder};
    // Three files joined by hand: every directory points to the next, and every offset moves along.
    let mut out: Vec<u8> = vec![];
    let mut link = 4;
    for (n, (w, h)) in [(30u32, 20u32), (50, 10), (8, 60)].into_iter().enumerate() {
        let img = RgbImage::from_pixel(w, h, Rgb([n as u8 * 100, 7, 9]));
        let mut c = Cursor::new(vec![]);
        TiffEncoder::new(&mut c)
            .write_image(&img, w, h, image::ExtendedColorType::Rgb8)
            .unwrap();
        let mut b = c.into_inner();
        let get = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        assert!(b.starts_with(b"II"));
        let shift = out.len() as u32;
        let dir = get(&b, 4) as usize;
        let count = u16::from_le_bytes([b[dir], b[dir + 1]]) as usize;
        for e in 0..count {
            let at = dir + 2 + e * 12;
            let tag = u16::from_le_bytes([b[at], b[at + 1]]);
            let kind = u16::from_le_bytes([b[at + 2], b[at + 3]]);
            let n = get(&b, at + 4) as usize * [0, 1, 1, 2, 4, 8][kind as usize];
            if n > 4 {
                let list = get(&b, at + 8);
                if tag == 273 {
                    for i in 0..n / 4 {
                        let p = list as usize + i * 4;
                        let v = get(&b, p) + shift;
                        b[p..p + 4].copy_from_slice(&v.to_le_bytes());
                    }
                }
                b[at + 8..at + 12].copy_from_slice(&(list + shift).to_le_bytes());
            } else if tag == 273 {
                let v = get(&b, at + 8) + shift;
                b[at + 8..at + 12].copy_from_slice(&v.to_le_bytes());
            }
        }
        let next = (dir + 2 + count * 12) as u32 + shift;
        if n > 0 {
            out[link..link + 4].copy_from_slice(&(dir as u32 + shift).to_le_bytes());
        }
        link = next as usize;
        out.extend(b);
    }
    out
}

#[test]
fn any_page_of_a_tiff_can_be_chosen() {
    let b = many_pages();
    let i = decode::inspect(&b, "scan.tif").unwrap();
    assert_eq!((i.frames, i.page_sizes), (3, vec![[30, 20], [50, 10], [8, 60]]));
    for (n, size) in [(30, 20), (50, 10), (8, 60)].into_iter().enumerate() {
        let p = decode::decode_page(&b, n as u32).unwrap();
        assert_eq!(p.size(), size);
        assert_eq!(p.image().to_rgb8().get_pixel(3, 3).0, [n as u8 * 100, 7, 9]);
        assert!(p.warnings.is_empty());
    }
    assert!(decode(&b, None)
        .unwrap()
        .warnings
        .iter()
        .any(|w| w.code == "first-page-only"));
    assert!(decode::decode_page(&b, 3).is_err());
}

#[test]
fn an_icon_holds_every_size_with_clean_edges() {
    // White on nothing: a careless scaler mixes in the black that hides under transparency.
    let img = RgbaImage::from_fn(512, 256, |x, y| {
        let r = ((x as f32 - 256.0).powi(2) + (y as f32 - 128.0).powi(2)).sqrt();
        Rgba(if r < 100.0 { [255, 255, 255, 255] } else { [0, 0, 0, 0] })
    });
    let b = run(&png(img), &[r#"{"op":"encode","format":"ico"}"#]).unwrap().bytes;
    let count = u16::from_le_bytes([b[4], b[5]]) as usize;
    let mut sizes = vec![];
    for i in 0..count {
        let e = &b[6 + i * 16..22 + i * 16];
        let n = u32::from_le_bytes(e[8..12].try_into().unwrap()) as usize;
        let at = u32::from_le_bytes(e[12..16].try_into().unwrap()) as usize;
        let p = image::load_from_memory(&b[at..at + n]).unwrap().to_rgba8();
        assert_eq!((p.width() % 256) as u8, e[0]);
        assert!(
            p.pixels().filter(|p| p[3] > 8).all(|p| p[0] > 245),
            "{} has a dark rim",
            p.width()
        );
        // The picture is twice as wide as high, so a quarter stays free above and below.
        let first = (0..p.height())
            .find(|y| (0..p.width()).any(|x| p.get_pixel(x, *y)[3] > 128))
            .unwrap();
        assert!(
            first.abs_diff((p.height() as f32 * 0.305) as u32) <= 1,
            "{first} of {}",
            p.height()
        );
        sizes.push(p.width());
    }
    assert_eq!(sizes, [16, 32, 48, 64, 128, 256]);
}

#[test]
fn ico_facts_report_actual_entry_dimensions() {
    let img = RgbImage::from_pixel(640, 480, Rgb([20, 40, 60]));
    let e = run(&png(img), &[r#"{"op":"encode","format":"ico"}"#]).unwrap();
    let info = ff_imaging::decode::inspect(&e.bytes, "icon.ico").unwrap();
    assert_eq!((e.facts.width, e.facts.height), (Some(256), Some(256)));
    assert_eq!((e.facts.width, e.facts.height), (Some(info.width), Some(info.height)));
}

#[test]
fn opaque_pad_resize_reports_alpha_flattening_only_when_transparent_pixels_exist() {
    let opaque = RgbImage::from_pixel(640, 480, Rgb([100, 120, 140]));
    let src = png(opaque);
    // Explicit opaque background leaves no transparency, so JPEG emits no alpha-flattened warning.
    let e = run(
        &src,
        &[
            r##"{"op":"resize","width":500,"height":500,"mode":"pad","background":"#ffffff"}"##,
            r#"{"op":"encode","format":"jpeg"}"#,
        ],
    )
    .unwrap();
    assert!(!e.facts.warnings.iter().any(|w| w.code == "alpha-flattened"));
    // Transparent default pad bars on PNG remain transparent.
    let e_png = run(&src, &[r#"{"op":"resize","width":500,"height":500,"mode":"pad"}"#, PNG]).unwrap();
    let p = pixels(&e_png.bytes);
    assert_eq!(p.get_pixel(0, 0).0[3], 0);
    // When those transparent pad bars are encoded to JPEG, alpha-flattened accurately reports the fill.
    let e_jpg = run(
        &src,
        &[
            r#"{"op":"resize","width":500,"height":500,"mode":"pad"}"#,
            r#"{"op":"encode","format":"jpeg"}"#,
        ],
    )
    .unwrap();
    assert!(e_jpg.facts.warnings.iter().any(|w| w.code == "alpha-flattened"));
}

#[test]
fn animations_keep_their_timing_and_number_of_plays() {
    let gif = {
        let mut out = vec![];
        let mut e = image::codecs::gif::GifEncoder::new(&mut out);
        e.set_repeat(image::codecs::gif::Repeat::Finite(2)).unwrap();
        for (i, ms) in [70u32, 300, 1200].into_iter().enumerate() {
            let f = RgbaImage::from_pixel(20, 10, Rgba([i as u8 * 90, 0, 0, 255]));
            e.encode_frame(image::Frame::from_parts(
                f,
                0,
                0,
                image::Delay::from_numer_denom_ms(ms, 1),
            ))
            .unwrap();
        }
        drop(e);
        out
    };
    let times = |b: &[u8]| {
        let p = decode(b, None).unwrap();
        (p.frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(), p.plays)
    };
    assert_eq!(times(&gif), (vec![70, 300, 1200], 3));
    for f in ["gif", "webp", "png"] {
        let e = format!(r#"{{"op":"encode","format":"{f}","quality":90}}"#);
        let r = run(&gif, &[r#"{"op":"resize","width":10}"#, &e]).unwrap();
        assert_eq!(times(&r.bytes), (vec![70, 300, 1200], 3), "{f}");
    }
}

#[test]
fn turning_happens_once_also_for_tiff() {
    // An entry for the orientation is put in place of the resolution unit, which this test does not need.
    let mut b = save(
        RgbImage::from_fn(30, 20, |x, _| Rgb([x as u8 * 8, 0, 0])),
        image::ImageFormat::Tiff,
    );
    let dir = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
    let n = u16::from_le_bytes([b[dir], b[dir + 1]]) as usize;
    let at = (0..n).map(|i| dir + 2 + i * 12).find(|e| b[*e..*e + 2] == [40, 1]);
    let at = at.expect("a resolution unit");
    b[at..at + 12].copy_from_slice(&[18, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0]);
    let i = decode::inspect(&b, "a.tif").unwrap();
    assert_eq!((i.width, i.height, i.orientation), (20, 30, 6));
    let e = run(
        &b,
        &[
            r#"{"op":"orient","mode":"auto"}"#,
            r#"{"op":"crop","x":0,"y":0,"width":20,"height":30}"#,
            PNG,
        ],
    )
    .unwrap();
    let p = pixels(&e.bytes);
    assert_eq!(p.dimensions(), (20, 30));
    assert!(p.get_pixel(5, 0)[0] < 5 && p.get_pixel(5, 29)[0] > 220);
}

#[test]
fn photoshop_files_show_their_finished_picture() {
    let drawn = |x: u32, y: u32| [(x * 6) as u8, (y * 10) as u8, 90];
    for f in ["rgba.psd", "deep.psd", "cmyk.psd"] {
        let b = made(f);
        assert_eq!(decode::inspect(&b, f).unwrap().format, "psd");
        let p = decode(&b, None).unwrap();
        assert_eq!(p.size(), (40, 24), "{f}");
        let i = p.image().to_rgba8();
        for (x, y) in [(0, 0), (10, 5), (28, 20)] {
            let (g, d) = (i.get_pixel(x, y), drawn(x, y));
            assert!((0..3).all(|c| g[c].abs_diff(d[c]) <= 2), "{f} {x},{y}: {g:?} {d:?}");
        }
        assert_eq!(f == "deep.psd", matches!(p.image(), DynamicImage::ImageRgba16(_)));
    }
    let g = decode(&made("grey.psd"), None).unwrap().image().to_rgba8();
    assert!(g.pixels().all(|p| p[0] == p[1] && p[1] == p[2]) && g.get_pixel(28, 20)[0] > g.get_pixel(0, 0)[0]);
    let layered = decode(&made("rgba.psd"), None).unwrap();
    assert!(layered.warnings.iter().any(|w| w.code == "layers-merged"));
    for cut in (0..made("rgba.psd").len()).step_by(11) {
        assert!(decode(&made("rgba.psd")[..cut], None).is_err());
    }
}

/// A camera RAW file opens through its embedded preview, not as a shrunken tiny image.
#[test]
fn camera_raw_opens_embedded_preview() {
    let preview = save(
        RgbImage::from_fn(48, 32, |x, y| Rgb([(x * 5) as u8, (y * 7) as u8, 90])),
        image::ImageFormat::Jpeg,
    );
    // Minimal DNG-like TIFF: DNGVersion marks it as camera RAW; tags 513/514 point to the JPEG preview.
    let mut b = Vec::new();
    b.extend_from_slice(b"II*\0");
    b.extend_from_slice(&8u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes());
    for (tag, val) in [(513u16, 0u32), (514u16, preview.len() as u32)] {
        b.extend_from_slice(&tag.to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&val.to_le_bytes());
    }
    // DNGVersion (50706), type BYTE, count 4, inline.
    b.extend_from_slice(&50706u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&4u32.to_le_bytes());
    b.extend_from_slice(&[1, 4, 0, 0]);
    b.extend_from_slice(&0u32.to_le_bytes());
    let jpeg_off = b.len() as u32;
    // patch tag 513 value (first entry's value field)
    b[18..22].copy_from_slice(&jpeg_off.to_le_bytes());
    b.extend_from_slice(&preview);

    let pic = decode(&b, None).unwrap();
    assert_eq!(pic.size(), (48, 32));
    assert!(pic.warnings.iter().any(|w| w.code == "raw-preview-used"));
    // Real decode: preview pixels are present, not a blank or shrunken image.
    let px = pic.image().to_rgba8();
    let p = px.get_pixel(10, 5).0;
    assert!(
        p[0].abs_diff(50) <= 8 && p[1].abs_diff(35) <= 8 && p[2].abs_diff(90) <= 8,
        "{p:?}"
    );
}

#[test]
fn scaling_down_leaves_no_dark_rim_around_transparent_logos() {
    let logo = png(RgbaImage::from_fn(200, 200, |x, y| {
        Rgba(if (x / 20 + y / 20) % 2 == 0 {
            [250, 200, 40, 255]
        } else {
            [0, 0, 0, 0]
        })
    }));
    for step in [
        r#"{"op":"resize","width":37}"#,
        r#"{"op":"rotate","degrees":13}"#,
        r#"{"op":"resize","width":333}"#,
    ] {
        let i = pixels(&run(&logo, &[step, PNG]).unwrap().bytes);
        let seen = i.pixels().filter(|p| p[3] > 64);
        assert!(seen.clone().count() > 300);
        for p in seen {
            assert!(p[0] > 242 && p[1] > 192 && p[2] > 26, "{step}: {p:?}");
        }
    }
    let _ = geometry::colour("#fff").unwrap();
}
