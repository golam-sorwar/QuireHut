use ff_core::{Adjust, Operation, PartKind, PartMask};
use ff_imaging::{Frame, Picture};
use image::{DynamicImage, GrayImage, Rgba, RgbaImage};

fn pic(w: u32, h: u32, px: [u8; 4]) -> Picture {
    Picture {
        frames: vec![Frame {
            image: DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, Rgba(px))),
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
        policy: ff_core::MetadataPolicy::Preserve,
        warnings: vec![],
    }
}

fn bright() -> Adjust {
    Adjust {
        brightness: 100.0,
        ..Default::default()
    }
}

#[test]
fn subject_and_background_masks_use_known_guess() {
    let guess = GrayImage::from_fn(4, 1, |x, _| image::Luma([if x < 2 { 255 } else { 0 }]));
    let mut p = pic(4, 1, [100, 100, 100, 255]);
    let op = Operation::AdjustPart {
        adjust: bright(),
        mask: PartMask {
            kind: PartKind::Subject,
            ..Default::default()
        },
    };
    ff_worker::cutout::adjust_part(&mut p, &op, Some(&guess)).unwrap();
    let img = p.image().to_rgba8();
    assert!(img.get_pixel(0, 0)[0] > 100);
    assert_eq!(img.get_pixel(3, 0)[0], 100);

    let mut p = pic(4, 1, [100, 100, 100, 255]);
    let op = Operation::AdjustPart {
        adjust: bright(),
        mask: PartMask {
            kind: PartKind::Background,
            ..Default::default()
        },
    };
    ff_worker::cutout::adjust_part(&mut p, &op, Some(&guess)).unwrap();
    let img = p.image().to_rgba8();
    assert_eq!(img.get_pixel(0, 0)[0], 100);
    assert!(img.get_pixel(3, 0)[0] > 100);
}

#[test]
fn subject_mask_can_be_inverted() {
    let guess = GrayImage::from_fn(4, 1, |x, _| image::Luma([if x < 2 { 255 } else { 0 }]));
    let mut p = pic(4, 1, [100, 100, 100, 255]);
    let op = Operation::AdjustPart {
        adjust: bright(),
        mask: PartMask {
            kind: PartKind::Subject,
            invert: true,
            ..Default::default()
        },
    };
    ff_worker::cutout::adjust_part(&mut p, &op, Some(&guess)).unwrap();
    let img = p.image().to_rgba8();
    assert_eq!(img.get_pixel(0, 0)[0], 100);
    assert!(img.get_pixel(3, 0)[0] > 100);
}

#[test]
fn no_clear_subject_gives_clear_error() {
    let mut p = pic(64, 64, [120, 120, 120, 255]);
    let op = Operation::AdjustPart {
        adjust: bright(),
        mask: PartMask {
            kind: PartKind::Subject,
            ..Default::default()
        },
    };
    let err = ff_worker::cutout::adjust_part(&mut p, &op, None).unwrap_err();
    let msg = err.to_string().to_lowercase();
    assert!(
        msg.contains("no clear subject") || msg.contains("model") || msg.contains("background"),
        "{msg}"
    );
}
