use ff_core::MetadataPolicy;
use ff_imaging::{codec, decode::decode, Frame, Picture, Plays};
use image::{DynamicImage, Rgba, RgbaImage};

fn pic(image: DynamicImage) -> Picture {
    Picture {
        frames: vec![Frame { image, delay_ms: 0 }],
        icc: None,
        hdr: None,
        exif: None,
        ppi: None,
        source_format: "png".into(),
        orientation: 1,
        plays: 0 as Plays,
        touched: true,
        policy: MetadataPolicy::Preserve,
        warnings: vec![],
    }
}

fn settings() -> codec::Settings {
    codec::Settings {
        quality: 85,
        lossless: false,
        progressive: false,
        full_chroma: false,
        background: [255, 255, 255, 255],
    }
}

#[test]
fn large_photo_png_roundtrips_exactly() {
    // >4M pixels, many colours, with transparency: should skip oxipng but keep pixels exact.
    let (w, h) = (2001u32, 2001u32);
    let mut img = RgbaImage::new(w, h);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let r = ((x * 7 + y * 3) % 256) as u8;
        let g = ((x * 13 + y * 5) % 256) as u8;
        let b = ((x * 17 + y * 11) % 256) as u8;
        let a = if (x + y) % 97 == 0 { 120 } else { 255 };
        *p = Rgba([r, g, b, a]);
    }
    let original = DynamicImage::ImageRgba8(img);
    let encoded = codec::encode(&pic(original.clone()), ff_core::ImageFormat::Png, &settings()).unwrap();
    let back = decode(&encoded, None).unwrap();
    assert_eq!(back.frames[0].image.to_rgba8(), original.to_rgba8());
}

#[test]
fn large_screenshot_stays_small_and_16bit_transparent_roundtrips() {
    // Few-colour "screenshot": >4M pixels but should still be optimised (small).
    let (w, h) = (2200u32, 2000u32); // 4_400_000 pixels
    let mut img = RgbaImage::new(w, h);
    let colours = [
        Rgba([245, 246, 250, 255]),
        Rgba([30, 30, 30, 255]),
        Rgba([0, 122, 255, 255]),
        Rgba([255, 255, 255, 255]),
    ];
    for (x, y, p) in img.enumerate_pixels_mut() {
        let idx = ((x / 110) + (y / 200)) as usize % colours.len();
        *p = colours[idx];
    }
    let original = DynamicImage::ImageRgba8(img);
    let encoded = codec::encode(&pic(original.clone()), ff_core::ImageFormat::Png, &settings()).unwrap();
    let back = decode(&encoded, None).unwrap();
    assert_eq!(back.frames[0].image.to_rgba8(), original.to_rgba8());
    // Few colours should still get oxipng: much smaller than an unoptimised photo-sized PNG would be.
    assert!(
        encoded.len() < 500_000,
        "screenshot PNG too large: {} bytes",
        encoded.len()
    );

    // 16-bit with transparency roundtrips exactly.
    let mut img16: image::ImageBuffer<image::Rgba<u16>, Vec<u16>> = image::ImageBuffer::new(64, 64);
    for (x, y, p) in img16.enumerate_pixels_mut() {
        let v = (x as u16) * 1024 + (y as u16) * 4;
        let a = if (x + y) % 5 == 0 { 0 } else { 65535 };
        *p = image::Rgba([v, 65535 - v, v / 2, a]);
    }
    let original16 = DynamicImage::ImageRgba16(img16);
    let encoded16 = codec::encode(&pic(original16.clone()), ff_core::ImageFormat::Png, &settings()).unwrap();
    let back16 = decode(&encoded16, None).unwrap();
    assert_eq!(back16.frames[0].image.to_rgba16(), original16.to_rgba16());
}
