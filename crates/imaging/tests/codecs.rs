//! HEIC and AVIF. The files in `made` come from another encoder, so reading them is a check from outside.
use ff_core::FfError;
use ff_imaging::{decode::decode, heic, Picture};
use image::Rgba;

fn made(f: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/made/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
/// What was drawn: red, green, blue and a gradient, one in each quarter.
fn drawn(x: u32, y: u32, w: u32, h: u32) -> [u8; 3] {
    match (x < w / 2, y < h / 2) {
        (true, true) => [220, 30, 40],
        (false, true) => [30, 180, 60],
        (true, false) => [40, 60, 210],
        _ => [(x * 255 / w) as u8, (y * 255 / h) as u8, 128],
    }
}
/// Average difference from the drawing.
fn off(p: &Picture, w: u32, h: u32) -> f64 {
    assert_eq!(p.size(), (w, h));
    let i = p.frames[0].image.to_rgba8();
    let sum: u64 = i
        .enumerate_pixels()
        .flat_map(|(x, y, p)| {
            let d = drawn(x, y, w, h);
            (0..3).map(move |c| p[c].abs_diff(d[c]) as u64)
        })
        .sum();
    sum as f64 / (w * h * 3) as f64
}

#[test]
fn avif_pictures_of_every_layout_look_as_drawn() {
    for (f, limit) in [
        ("lossless.avif", 0.0),
        ("half.avif", 4.0),
        ("full-ten.avif", 1.5),
        ("deep-limited.avif", 3.0),
    ] {
        let p = decode(&made(f), None).unwrap();
        let d = off(&p, 96, 64);
        assert!(d <= limit, "{f} is off by {d}");
        assert!(p.warnings.is_empty() && p.source_format == "avif", "{f}");
        // More than eight bits are kept.
        let deep = p.frames[0].image.color().bytes_per_pixel() == 8;
        assert_eq!(deep, f.contains("ten") || f.contains("deep"), "{f}");
    }
    let g = decode(&made("grey.avif"), None).unwrap();
    let i = g.frames[0].image.to_rgba8();
    let l = |c: [u32; 3]| ((c[0] * 299 + c[1] * 587 + c[2] * 114) / 1000) as u8;
    for (x, y) in [(20, 15), (70, 15), (20, 50)] {
        let p = i.get_pixel(x, y);
        assert!(p[0] == p[1] && p[1] == p[2]);
        assert!(p[0].abs_diff(l(drawn(x, y, 96, 64).map(u32::from))) < 4);
    }
}

#[test]
fn avif_tiles_turns_and_transparency_are_put_together() {
    let p = decode(&made("grid.avif"), None).unwrap();
    assert_eq!(p.size(), (256, 128));
    let i = p.frames[0].image.to_rgba8();
    for (x, y) in [(60, 30), (190, 30), (60, 100), (127, 63), (129, 63)] {
        let d = drawn(x, y, 256, 128);
        assert!((0..3).all(|c| i.get_pixel(x, y)[c].abs_diff(d[c]) < 12), "{x},{y}");
    }

    // A quarter turn to the left, then top and bottom swapped.
    let p = decode(&made("turned.avif"), None).unwrap();
    assert_eq!((p.size(), p.orientation), ((64, 96), 1));
    let i = p.frames[0].image.to_rgba8();
    let at = |x, y, c: [u8; 3]| {
        let p = i.get_pixel(x, y);
        assert!((0..3).all(|k| p[k].abs_diff(c[k]) < 8), "{x},{y} is {p:?}");
    };
    at(16, 24, [220, 30, 40]);
    at(48, 24, [40, 60, 210]);
    at(16, 72, [30, 180, 60]);

    for f in ["alpha.avif", "prem.avif"] {
        let p = decode(&made(f), None).unwrap();
        let i = p.frames[0].image.to_rgba8();
        assert!(i.get_pixel(20, 0)[3] < 12 && i.get_pixel(20, 63)[3] > 243, "{f}");
        let Rgba([r, g, b, a]) = *i.get_pixel(20, 28);
        assert!(
            (100..=128).contains(&a) && r.abs_diff(220) < 12 && g.abs_diff(30) < 12 && b.abs_diff(40) < 12,
            "{f} {r} {g} {b} {a}"
        );
    }
}

#[test]
fn damaged_containers_are_refused_without_a_crash() {
    for f in ["half.avif", "grid.avif", "alpha.avif", "turned.avif"] {
        let good = made(f);
        for cut in (0..good.len()).step_by(7) {
            let _ = decode(&good[..cut], None);
        }
        let mut s = 0x2545_F491u32;
        for _ in 0..300 {
            let mut b = good.clone();
            for _ in 0..3 {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                let n = b.len();
                b[12 + s as usize % (n - 12)] ^= (s >> 24) as u8;
            }
            let _ = decode(&b, None);
        }
    }
}

#[test]
fn heic_pictures_open_when_this_computer_can() {
    // Every Mac comes with the codec.
    assert!(heic::ready() || !cfg!(any(target_os = "macos", feature = "heif")));
    if !heic::ready() {
        let e = decode(&made("plain.heic"), None).err();
        assert!(
            matches!(e, Some(FfError::PackMissing { ref pack }) if pack == "heif"),
            "{e:?}"
        );
        return;
    }
    let p = decode(&made("plain.heic"), None).unwrap();
    let d = off(&p, 96, 64);
    assert!(d < 4.0, "{d}");
    let p = decode(&made("alpha.heic"), None).unwrap();
    let i = p.frames[0].image.to_rgba8();
    assert!(i.get_pixel(20, 0)[3] < 12 && i.get_pixel(20, 63)[3] > 243);
    let Rgba([r, g, b, a]) = *i.get_pixel(20, 28);
    assert!((100..=128).contains(&a) && r.abs_diff(220) < 14 && g.abs_diff(30) < 14 && b.abs_diff(40) < 14);
    // A damaged picture is the file's fault, not a missing codec.
    let mut bad = made("plain.heic");
    let n = bad.len() - 200;
    bad.truncate(n);
    assert!(!matches!(decode(&bad, None), Err(FfError::PackMissing { .. })));
}

/// Our own encoder and a phone-sized picture: a decoder that only copes with tiny files would pass above.
#[test]
fn a_large_avif_we_saved_opens_again() {
    let img = image::RgbImage::from_fn(1600, 1200, |x, y| {
        image::Rgb([(x / 7) as u8, (y / 5) as u8, ((x + y) / 11) as u8])
    });
    let mut c = std::io::Cursor::new(vec![]);
    img.write_to(&mut c, image::ImageFormat::Png).unwrap();
    let step = serde_json::from_str(r#"{"op":"encode","format":"avif","quality":80}"#).unwrap();
    let e = ff_imaging::solve::encode(decode(c.get_ref(), None).unwrap(), c.get_ref(), &step, &|| false).unwrap();
    let p = decode(&e.bytes, None).unwrap();
    assert_eq!(p.size(), (1600, 1200));
    let b = p.frames[0].image.to_rgb8();
    let sum: u64 = img
        .as_raw()
        .iter()
        .zip(b.as_raw())
        .map(|(a, b)| a.abs_diff(*b) as u64)
        .sum();
    assert!((sum as f64 / img.as_raw().len() as f64) < 2.0);
}

/// Inserts an `irot` box into `moving.avif` inside the main track's `stsd -> av01` sample entry,
/// updating ancestor box sizes and shifting `stco` / `iloc` offsets to keep `mdat` intact.
fn rotated_moving_avif_in_track(angle_ccw_90: u8) -> Vec<u8> {
    let mut b = made("moving.avif");
    let irot = [0, 0, 0, 9, b'i', b'r', b'o', b't', angle_ccw_90 & 3];
    let stsd_at = b.windows(4).position(|w| w == b"stsd").unwrap() - 4;
    let av01_at = stsd_at + b[stsd_at..].windows(4).position(|w| w == b"av01").unwrap() - 4;
    let av01_len = u32::from_be_bytes(b[av01_at..av01_at + 4].try_into().unwrap()) as usize;
    let insert_at = av01_at + av01_len;
    b.splice(insert_at..insert_at, irot);
    let delta = irot.len() as u32;
    let grow_at = |buf: &mut [u8], at: usize| {
        let sz = u32::from_be_bytes(buf[at..at + 4].try_into().unwrap()) + delta;
        buf[at..at + 4].copy_from_slice(&sz.to_be_bytes());
    };
    for tag in [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd"] {
        let at = b.windows(4).position(|w| w == tag).unwrap() - 4;
        grow_at(&mut b, at);
    }
    grow_at(&mut b, av01_at);
    // Shift both track stco offsets and both meta iloc extent offsets by +delta.
    let mut pos = 0;
    while let Some(rel) = b[pos..].windows(4).position(|w| w == b"stco") {
        let at = pos + rel - 4;
        let off = at + 16;
        let v = u32::from_be_bytes(b[off..off + 4].try_into().unwrap()) + delta;
        b[off..off + 4].copy_from_slice(&v.to_be_bytes());
        pos = at + 20;
    }
    let iloc_at = b.windows(4).position(|w| w == b"iloc").unwrap() - 4;
    for off in [iloc_at + 22, iloc_at + 36] {
        let v = u32::from_be_bytes(b[off..off + 4].try_into().unwrap()) + delta;
        b[off..off + 4].copy_from_slice(&v.to_be_bytes());
    }
    b
}

/// Inserts an `irot` box into `moving.avif` on the `meta` primary item (`ipco` + `ipma`)
/// without modifying the `moov` track sample entry, shifting `iloc` and `stco` offsets.
fn rotated_moving_avif_in_meta(angle_ccw_90: u8) -> Vec<u8> {
    let mut b = made("moving.avif");
    let irot = [0, 0, 0, 9, b'i', b'r', b'o', b't', angle_ccw_90 & 3];
    let ipco_at = b.windows(4).position(|w| w == b"ipco").unwrap() - 4;
    let ipco_len = u32::from_be_bytes(b[ipco_at..ipco_at + 4].try_into().unwrap()) as usize;
    let insert_irot = ipco_at + ipco_len;
    b.splice(insert_irot..insert_irot, irot);
    // In moving.avif, ipco originally has 7 properties (1..=7); the new irot is property #8.
    // Item 1 in ipma has 4 associations (offset +18..+22 from ipma start); insert property #8 there.
    let ipma_at = b.windows(4).position(|w| w == b"ipma").unwrap() - 4;
    assert_eq!(b[ipma_at + 18], 4);
    b[ipma_at + 18] = 5;
    b.insert(ipma_at + 23, 8);
    let grow = |buf: &mut [u8], tag: &[u8; 4], d: u32| {
        let at = buf.windows(4).position(|w| w == tag).unwrap() - 4;
        let sz = u32::from_be_bytes(buf[at..at + 4].try_into().unwrap()) + d;
        buf[at..at + 4].copy_from_slice(&sz.to_be_bytes());
    };
    grow(&mut b, b"ipco", 9);
    grow(&mut b, b"ipma", 1);
    grow(&mut b, b"iprp", 10);
    grow(&mut b, b"meta", 10);
    let delta = 10u32;
    let mut pos = 0;
    while let Some(rel) = b[pos..].windows(4).position(|w| w == b"stco") {
        let at = pos + rel - 4;
        let off = at + 16;
        let v = u32::from_be_bytes(b[off..off + 4].try_into().unwrap()) + delta;
        b[off..off + 4].copy_from_slice(&v.to_be_bytes());
        pos = at + 20;
    }
    let iloc_at = b.windows(4).position(|w| w == b"iloc").unwrap() - 4;
    for off in [iloc_at + 22, iloc_at + 36] {
        let v = u32::from_be_bytes(b[off..off + 4].try_into().unwrap()) + delta;
        b[off..off + 4].copy_from_slice(&v.to_be_bytes());
    }
    b
}

/// Strips `irot` from `phone.heic` while preserving its EXIF Orientation = 6 item.
fn exif_only_rotated_heic() -> Vec<u8> {
    let mut b = made("phone.heic");
    let irot_at = b.windows(4).position(|w| w == b"irot").unwrap() - 4;
    b.drain(irot_at..irot_at + 9);
    let ipma_at = b.windows(4).position(|w| w == b"ipma").unwrap() - 4;
    let ipma_len = u32::from_be_bytes(b[ipma_at..ipma_at + 4].try_into().unwrap()) as usize;
    b[ipma_at + ipma_len - 6] = 4;
    b[ipma_at + ipma_len - 2] = 0x03;
    b[ipma_at + ipma_len - 1] = 0x04;
    b.remove(ipma_at + ipma_len - 3);
    let shrink = |buf: &mut [u8], tag: &[u8; 4], delta: u32| {
        let at = buf.windows(4).position(|w| w == tag).unwrap() - 4;
        let sz = u32::from_be_bytes(buf[at..at + 4].try_into().unwrap()) - delta;
        buf[at..at + 4].copy_from_slice(&sz.to_be_bytes());
    };
    shrink(&mut b, b"ipco", 9);
    shrink(&mut b, b"ipma", 1);
    shrink(&mut b, b"iprp", 10);
    shrink(&mut b, b"meta", 10);
    let iloc_at = b.windows(4).position(|w| w == b"iloc").unwrap() - 4;
    for off in [iloc_at + 20, iloc_at + 38] {
        let v = u32::from_be_bytes(b[off..off + 4].try_into().unwrap()) - 10;
        b[off..off + 4].copy_from_slice(&v.to_be_bytes());
    }
    b
}

#[test]
fn animated_avif_honours_container_rotation() {
    for (label, bytes) in [
        ("track-stsd-irot", rotated_moving_avif_in_track(1)),
        ("meta-primary-irot", rotated_moving_avif_in_meta(1)),
    ] {
        let p = decode(&bytes, None).unwrap();
        assert_eq!((p.size(), p.orientation), ((64, 96), 1), "{label}");
        assert_eq!(
            p.frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(),
            [100, 250, 70],
            "{label}"
        );
        assert_eq!(p.plays, 3, "{label}");
        // Original moving.avif is 96x64; irot=1 (90 deg CCW / rotate270) maps (x, y) -> (y, 95 - x).
        for (n, f) in p.frames.iter().enumerate() {
            let i = f.image.to_rgba8();
            assert_eq!(i.dimensions(), (64, 96), "{label} frame {n}");
            let near = |x, y, want: [u8; 4]| {
                let got = i.get_pixel(x, y).0;
                assert!(
                    (0..4).all(|c| got[c].abs_diff(want[c]) < 14),
                    "{label} frame {n} ({x},{y}): got {got:?} want {want:?}"
                );
            };
            near(32, 95 - (28 + 20 * n as u32), [220, 30 + 80 * n as u8, 40, 255]);
            near(61, 95 - 48, [20, 90, 200, 128]);
            assert_eq!(i.get_pixel(2, 93)[3], 0, "{label} frame {n} transparent corner");
        }
        let info = ff_imaging::decode::inspect(&bytes, "rot.avif").unwrap();
        assert_eq!((info.width, info.height, info.frames), (64, 96, 3), "{label}");
    }
}

#[test]
fn exif_only_rotated_heic_is_upright_when_decoder_is_available() {
    let bytes = exif_only_rotated_heic();
    if !heic::ready() {
        let e = decode(&bytes, None).err();
        assert!(
            matches!(e, Some(FfError::PackMissing { ref pack }) if pack == "heif"),
            "{e:?}"
        );
        return;
    }
    let info = ff_imaging::decode::inspect(&bytes, "IMG_0001.HEIC").unwrap();
    assert_eq!((info.width, info.height, info.orientation), (600, 800, 1));
    let mut p = decode(&bytes, None).unwrap();
    assert_eq!((p.size(), p.orientation), ((600, 800), 1));
    let op: ff_core::Operation = serde_json::from_str(r#"{"op":"orient","mode":"auto"}"#).unwrap();
    ff_imaging::apply(&mut p, &op).unwrap();
    assert_eq!(p.size(), (600, 800));
    let px = p.frames[0].image.to_rgba8();
    // Red mark at top-left confirms upright orientation without double rotation.
    let mark = px.get_pixel(37, 37);
    assert!(mark[0] > 240 && mark[1] < 40, "{mark:?}");
}

#[test]
fn a_heic_that_says_it_is_upright_is_not_turned_by_the_camera_note() {
    if !heic::ready() {
        return;
    }
    let mut bytes = made("phone.heic");
    let irot_at = bytes.windows(4).position(|w| w == b"irot").unwrap();
    assert_eq!(bytes[irot_at + 4], 3);
    bytes[irot_at + 4] = 0;
    let info = ff_imaging::decode::inspect(&bytes, "edited.heic").unwrap();
    assert_eq!((info.width, info.height), (800, 600));
    assert_eq!(decode(&bytes, None).unwrap().size(), (800, 600));
}

/// Copies the main track's whole stsd box and puts the copy right after it, so the track has two
/// stsd boxes. Ancestor sizes grow and stco / iloc offsets move by the copied length.
fn with_second_track_stsd(mut b: Vec<u8>) -> Vec<u8> {
    let stsd_at = b.windows(4).position(|w| w == b"stsd").unwrap() - 4;
    let stsd_len = u32::from_be_bytes(b[stsd_at..stsd_at + 4].try_into().unwrap()) as usize;
    let copy = b[stsd_at..stsd_at + stsd_len].to_vec();
    b.splice(stsd_at + stsd_len..stsd_at + stsd_len, copy);
    let delta = stsd_len as u32;
    let grow_at = |buf: &mut [u8], at: usize| {
        let sz = u32::from_be_bytes(buf[at..at + 4].try_into().unwrap()) + delta;
        buf[at..at + 4].copy_from_slice(&sz.to_be_bytes());
    };
    for tag in [b"moov", b"trak", b"mdia", b"minf", b"stbl"] {
        let at = b.windows(4).position(|w| w == tag).unwrap() - 4;
        grow_at(&mut b, at);
    }
    let mut pos = 0;
    while let Some(rel) = b[pos..].windows(4).position(|w| w == b"stco") {
        let at = pos + rel - 4;
        let off = at + 16;
        let v = u32::from_be_bytes(b[off..off + 4].try_into().unwrap()) + delta;
        b[off..off + 4].copy_from_slice(&v.to_be_bytes());
        pos = at + 20;
    }
    let iloc_at = b.windows(4).position(|w| w == b"iloc").unwrap() - 4;
    for off in [iloc_at + 22, iloc_at + 36] {
        let v = u32::from_be_bytes(b[off..off + 4].try_into().unwrap()) + delta;
        b[off..off + 4].copy_from_slice(&v.to_be_bytes());
    }
    b
}

/// Names the primary item's irot (property #8, added by rotated_moving_avif_in_meta) the given
/// number of times in its ipma list.
fn with_repeated_primary_irot(mut b: Vec<u8>, repeats: usize) -> Vec<u8> {
    let ipma_at = b.windows(4).position(|w| w == b"ipma").unwrap() - 4;
    assert_eq!(b[ipma_at + 18], 5);
    assert_eq!(b[ipma_at + 23], 8);
    b[ipma_at + 18] = 5 + (repeats - 1) as u8;
    for _ in 1..repeats {
        b.insert(ipma_at + 24, 8);
    }
    let delta = (repeats - 1) as u32;
    let grow = |buf: &mut [u8], tag: &[u8; 4], d: u32| {
        let at = buf.windows(4).position(|w| w == tag).unwrap() - 4;
        let sz = u32::from_be_bytes(buf[at..at + 4].try_into().unwrap()) + d;
        buf[at..at + 4].copy_from_slice(&sz.to_be_bytes());
    };
    grow(&mut b, b"ipma", delta);
    grow(&mut b, b"iprp", delta);
    grow(&mut b, b"meta", delta);
    let mut pos = 0;
    while let Some(rel) = b[pos..].windows(4).position(|w| w == b"stco") {
        let at = pos + rel - 4;
        let off = at + 16;
        let v = u32::from_be_bytes(b[off..off + 4].try_into().unwrap()) + delta;
        b[off..off + 4].copy_from_slice(&v.to_be_bytes());
        pos = at + 20;
    }
    let iloc_at = b.windows(4).position(|w| w == b"iloc").unwrap() - 4;
    for off in [iloc_at + 22, iloc_at + 36] {
        let v = u32::from_be_bytes(b[off..off + 4].try_into().unwrap()) + delta;
        b[off..off + 4].copy_from_slice(&v.to_be_bytes());
    }
    b
}

#[test]
fn animated_avif_with_transforms_split_across_stsd_boxes_is_refused() {
    // Two stsd boxes, each with one irot, must not add up to two turns.
    let two = with_second_track_stsd(rotated_moving_avif_in_track(1));
    let e = decode(&two, None).err();
    assert!(matches!(e, Some(FfError::Damaged { .. })), "{e:?}");

    // The same layout without transforms is still one ordinary animation.
    let plain = with_second_track_stsd(made("moving.avif"));
    let p = decode(&plain, None).unwrap();
    assert_eq!((p.size(), p.frames.len()), ((96, 64), 3));
}

#[test]
fn animated_avif_with_repeated_primary_irot_is_refused() {
    // One association keeps the existing fallback behaviour.
    let once = with_repeated_primary_irot(rotated_moving_avif_in_meta(1), 1);
    assert_eq!(decode(&once, None).unwrap().size(), (64, 96));

    for repeats in [2, 50] {
        let b = with_repeated_primary_irot(rotated_moving_avif_in_meta(1), repeats);
        let e = decode(&b, None).err();
        assert!(matches!(e, Some(FfError::Damaged { .. })), "{repeats}: {e:?}");
    }
}
