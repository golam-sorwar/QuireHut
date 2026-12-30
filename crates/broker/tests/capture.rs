//! Screen pictures and recordings, from the pieces the window sends to the file that is saved.
use ff_broker::*;
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::{json, Value};
use std::{
    io::Cursor,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Desk {
    files: Mutex<Vec<PathBuf>>,
    save: Mutex<Option<PathBuf>>,
    asked: Mutex<Vec<String>>,
    copied_picture: Mutex<Option<(u32, u32, Vec<u8>)>>,
    copied_file: Mutex<Option<PathBuf>>,
}
impl Shell for Desk {
    fn pick_files(&self, _: bool, _: &[&str]) -> Vec<PathBuf> {
        self.files.lock().unwrap().clone()
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        None
    }
    fn pick_save(&self, name: &str) -> Option<PathBuf> {
        self.asked.lock().unwrap().push(name.into());
        self.save.lock().unwrap().clone()
    }
    fn open(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn reveal(&self, _: &Path) -> std::io::Result<()> {
        Ok(())
    }
    fn open_website(&self) -> std::io::Result<()> {
        Ok(())
    }
    fn clipboard_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        self.copied_picture.lock().unwrap().clone()
    }
    fn copy_picture(&self, width: u32, height: u32, pixels: Vec<u8>) -> std::io::Result<()> {
        *self.copied_picture.lock().unwrap() = Some((width, height, pixels));
        Ok(())
    }
    fn copy_file(&self, path: &Path) -> std::io::Result<()> {
        *self.copied_file.lock().unwrap() = Some(path.to_path_buf());
        Ok(())
    }
    fn emit(&self, _: Event) {}
}
struct App {
    b: Arc<Broker>,
    shell: Arc<Desk>,
    dir: tempfile::TempDir,
}
impl App {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let shell = Arc::new(Desk::default());
        let worker = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/debug")
            .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX));
        let b = Broker::new(
            shell.clone(),
            Places {
                worker,
                config: dir.path().join("config"),
                cache: dir.path().join("cache"),
                version: "test".into(),
            },
        )
        .unwrap();
        Self { b, shell, dir }
    }
    fn call(&self, v: Value) -> Value {
        match self.b.run(serde_json::from_value(v.clone()).unwrap()) {
            Ok(Reply::Json(v)) => v,
            Ok(Reply::Pixels(_)) => panic!("pixels"),
            Err(e) => panic!("{v}: {e:?}"),
        }
    }
    fn take(&self, ask: Value, bytes: &[u8]) -> Result<Value, ff_core::FfError> {
        self.b.take(&ask.to_string(), bytes)
    }
    fn start(&self, made: &str) -> String {
        self.take(json!({"step":"start","made":made}), &[]).unwrap()["take"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    fn piece(&self, take: &str, at: usize, bytes: &[u8]) -> Result<Value, ff_core::FfError> {
        self.take(json!({"step":"piece","take":take,"at":at}), bytes)
    }
    fn choose(&self, name: &str) -> PathBuf {
        let to = self.dir.path().join(name);
        *self.shell.save.lock().unwrap() = Some(to.clone());
        to
    }
    fn run(&self, f: &Value, steps: Value) -> Value {
        let job = self.call(json!({"do":"start","request":{"schema":1,
            "inputs":[{"handle":f["handle"],"revision":f["revision"]}],"steps":steps,"pattern":"{stem}-edited.{ext}"}}));
        let t = Instant::now();
        loop {
            let s = self.call(json!({"do":"snapshot","job":job}));
            if ["completed", "failed", "cancelled"].contains(&s["state"].as_str().unwrap()) {
                assert_eq!(s["state"], "completed", "{s}");
                return s["items"][0]["outputs"][0].clone();
            }
            assert!(t.elapsed() < Duration::from_secs(180));
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}
const WEBM: &[u8] = &[0x1a, 0x45, 0xdf, 0xa3, 1, 2, 3, 4, 5, 6];

#[test]
fn pieces_are_joined_in_their_order_and_a_header_only_recording_is_not_published() {
    let a = App::new();
    let take = a.start("webm");
    a.piece(&take, 0, &WEBM[..6]).unwrap();
    assert!(a.piece(&take, 0, &WEBM[6..]).is_err(), "a repeated place is refused");
    assert_eq!(a.piece(&take, 6, &WEBM[6..]).unwrap(), 10);

    let folder = a.dir.path().join("cache/captures").join(format!("take-{take}"));
    assert_eq!(std::fs::read(folder.join("Screen recording.webm")).unwrap(), WEBM);

    // A header-only container is not a playable recording. Publishing fails and the bytes stay.
    assert!(a.take(json!({"step":"keep","take":take}), &[]).is_err());
    assert!(a.take(json!({"step":"save","take":take}), &[]).is_err());
    assert_eq!(std::fs::read(folder.join("Screen recording.webm")).unwrap(), WEBM);
    assert!(folder.join("take.json").is_file());

    // After publication failed the take is no longer live, so an ordinary discard removes only it.
    a.take(json!({"step":"drop","take":take}), &[]).unwrap();
    assert!(!folder.exists());
}

#[test]
fn only_a_whole_file_of_the_announced_kind_is_kept_or_saved() {
    let a = App::new();
    let to = a.choose("shot.png");
    let empty = a.start("png");
    let other = a.start("png");
    a.piece(&other, 0, b"#!/bin/sh\necho no\n").unwrap();
    for take in [empty, other] {
        for step in ["keep", "save"] {
            assert!(a.take(json!({"step":step,"take":take}), &[]).is_err(), "{step}");
        }
    }
    assert!(!to.exists() && a.shell.asked.lock().unwrap().is_empty());
    assert!(a.take(json!({"step":"start","made":"exe"}), &[]).is_err());
}

#[test]
fn a_piece_that_is_too_large_is_refused_and_a_dropped_take_is_gone() {
    let a = App::new();
    let take = a.start("webm");
    assert!(a.piece(&take, 0, &vec![0; (8 << 20) + 1]).is_err());
    a.piece(&take, 0, WEBM).unwrap();
    assert!(
        a.take(json!({"step":"drop","take":take}), &[]).is_err(),
        "a live recording is not deleted without an explicit release"
    );
    assert!(folder_of(&a, &take).join("Screen recording.webm").is_file());
    a.take(json!({"step":"drop","take":take,"release":true}), &[]).unwrap();
    assert!(a.piece(&take, WEBM.len(), WEBM).is_err());
    for made_up in ["..", "../../config", "0123"] {
        assert!(a.take(json!({"step":"drop","take":made_up}), &[]).is_err());
    }
}

#[test]
fn a_covered_part_of_a_screen_picture_is_not_in_the_saved_file() {
    let a = App::new();
    // Every pixel differs from its neighbours, so a copy of any of them would show.
    let shot = RgbaImage::from_fn(120, 90, |x, y| Rgba([(x * 2) as u8, (y * 2) as u8, 200, 255]));
    let mut png = Cursor::new(Vec::new());
    shot.write_to(&mut png, ImageFormat::Png).unwrap();
    let take = a.start("png");
    a.piece(&take, 0, png.get_ref()).unwrap();
    let file = a.take(json!({"step":"keep","take":take}), &[]).unwrap();
    assert_eq!(file["name"], "Screen picture.png");

    let output = a.run(
        &file,
        json!([{"op":"orient","mode":"auto"},
            {"op":"obscure","areas":[{"x":20,"y":30,"w":50,"h":25}],"mode":"opaque"},
            {"op":"metadata","policy":"remove-personal"},
            {"op":"encode","format":"png"}]),
    );
    let to = a.choose("covered.png");
    let g = a.call(json!({"do":"pickSave","name":"covered.png"}));
    let r = a.call(json!({"do":"saveDrafts","handles":[output["handle"]],"grant":g["grant"],"conflict":"number"}));
    assert!(r[0]["error"].is_null(), "{r}");

    let saved = image::open(&to).unwrap().to_rgba8();
    assert_eq!(saved.dimensions(), (120, 90));
    for (x, y, p) in saved.enumerate_pixels() {
        if (20..70).contains(&x) && (30..55).contains(&y) {
            assert_eq!(p.0, [0, 0, 0, 255], "covered at {x},{y}");
        } else {
            assert_eq!(p, shot.get_pixel(x, y), "kept at {x},{y}");
        }
    }
}

#[test]
fn repeated_captures_stay_independent_and_copy_real_pixels_to_clipboard() {
    let a = App::new();
    let make_png = |r: u8| {
        let img = RgbaImage::from_fn(4, 3, |_, _| Rgba([r, 92, 54, 255]));
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png).unwrap();
        buf.into_inner()
    };

    let mut takes = Vec::new();
    for (idx, r) in [10u8, 80, 200].into_iter().enumerate() {
        let t = a.start("png");
        let bytes = make_png(r);
        a.piece(&t, 0, &bytes).unwrap();
        a.take(json!({"step":"keep","take":t}), &[]).unwrap();
        a.take(json!({"step":"meta","take":t,"label":format!("Shot {}", idx + 1)}), &[])
            .unwrap();
        takes.push(t);
    }

    // Copy the second take's pixels to clipboard and verify exact RGBA data.
    a.take(json!({"step":"copy","take":takes[1],"file":false}), &[])
        .unwrap();
    let (w, h, px) = a.shell.copied_picture.lock().unwrap().clone().unwrap();
    assert_eq!((w, h), (4, 3));
    assert_eq!(&px[..4], &[80, 92, 54, 255]);

    // Save the first take with a custom name without affecting the others.
    let to = a.choose("first-shot.png");
    let saved = a
        .take(json!({"step":"save","take":takes[0],"name":"first-shot.png"}), &[])
        .unwrap();
    assert_eq!(saved["name"], "first-shot.png");
    let reopened = image::open(&to).unwrap().to_rgba8();
    assert_eq!(reopened.get_pixel(0, 0).0, [10, 92, 54, 255]);

    // Discard the second take; third remains unsaved and intact.
    a.take(json!({"step":"drop","take":takes[1]}), &[]).unwrap();
    let list = a.take(json!({"step":"list"}), &[]).unwrap();
    let arr = list.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert!(arr.iter().any(|x| x["take"] == takes[0] && x["status"] == "saved"));
    assert!(arr.iter().any(|x| x["take"] == takes[2] && x["status"] == "unsaved"));
}

#[test]
fn segmented_recordings_checkpoint_and_recover_without_a_4gib_hard_cap() {
    let a = App::new();
    let started = a
        .take(json!({"step":"start","made":"mp4","label":"Demo"}), &[])
        .unwrap();
    let take = started["take"].as_str().unwrap().to_owned();
    let most = started["most"].as_u64().unwrap();
    assert!(
        most > (4u64 << 30) || ff_export::disk::free(a.dir.path()).is_some_and(|f| f <= (4u64 << 30) + (200 << 20)),
        "recording limit should follow available disk space rather than a fixed 4 GiB ceiling"
    );

    let mp4_head = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00";
    a.piece(&take, 0, mp4_head).unwrap();
    let seg1 = a.take(json!({"step":"segment","take":take}), &[]).unwrap();
    assert_eq!(seg1["segment"], 1);
    a.take(
        json!({"step":"piece","take":take,"at":0,"segment":1}),
        b"segment-one-data",
    )
    .unwrap();
    a.take(json!({"step":"meta","take":take,"bookmarks":[1500,4200]}), &[])
        .unwrap();

    // Active recording in the current run stays distinct from abandoned takes.
    let list = a.take(json!({"step":"list"}), &[]).unwrap();
    let entry = list.as_array().unwrap().iter().find(|x| x["take"] == take).unwrap();
    assert_eq!(entry["status"], "recording");
    assert_eq!(entry["active"], true);
    assert_eq!(entry["segments"], 2);
    assert_eq!(entry["bookmarks"], json!([1500, 4200]));

    // A live take is not opened or deleted by a request that is not its owner releasing it.
    assert!(a.take(json!({"step":"recover","take":take}), &[]).is_err());
    assert!(a.take(json!({"step":"drop","take":take}), &[]).is_err());
    let folder = folder_of(&a, &take);
    assert!(folder.join("Screen recording.mp4").is_file());
    assert!(folder.join("segment-0001.mp4").is_file());

    // Publishing the header-only segments fails and leaves every source file in place.
    assert!(a.take(json!({"step":"keep","take":take}), &[]).is_err());
    assert!(folder.join("Screen recording.mp4").is_file());
    assert!(folder.join("segment-0001.mp4").is_file());
    assert!(folder.join("take.json").is_file());

    let status = a.take(json!({"step":"status"}), &[]).unwrap();
    assert_eq!(status["takesCount"], 1);
    assert_eq!(status["unsavedCount"], 1);
}

fn folder_of(a: &App, take: &str) -> PathBuf {
    a.dir.path().join("cache/captures").join(format!("take-{take}"))
}

#[test]
fn real_multi_segment_recording_assembles_all_segments_and_reports_lost_intervals() {
    let ffmpeg = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/ffmpeg/quirehut-ffmpeg");
    let ffprobe = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/ffmpeg/quirehut-ffprobe");
    if !ffmpeg.is_file() || !ffprobe.is_file() {
        if std::env::var_os("FF_NEEDS_MEDIA").is_some() {
            panic!("media tools are required but quirehut-ffmpeg or quirehut-ffprobe is missing");
        }
        eprintln!("multi-segment decode test skipped: media tools are not in vendor/ffmpeg");
        return;
    }

    let a = App::new();
    let make_seg = |name: &str, rgb: [u8; 3], hz: f32| -> Vec<u8> {
        let img_path = a.dir.path().join(format!("{name}.png"));
        let wav_path = a.dir.path().join(format!("{name}.wav"));
        let out_path = a.dir.path().join(name);
        let img = RgbaImage::from_fn(160, 90, |_, _| Rgba([rgb[0], rgb[1], rgb[2], 255]));
        img.save(&img_path).unwrap();
        // Write 1 second of 16-bit mono PCM WAV at 48 kHz with a distinct sine frequency.
        let sr = 48_000u32;
        let data_bytes = sr * 2;
        let mut wav = Vec::with_capacity(44 + data_bytes as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&sr.to_le_bytes());
        wav.extend_from_slice(&(sr * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        for i in 0..sr {
            let s = (2.0 * std::f32::consts::PI * hz * (i as f32) / (sr as f32)).sin();
            wav.extend_from_slice(&((s * 12_000.0) as i16).to_le_bytes());
        }
        std::fs::write(&wav_path, wav).unwrap();

        let st = std::process::Command::new(&ffmpeg)
            .args(["-y", "-v", "error", "-loop", "1", "-framerate", "15", "-i"])
            .arg(&img_path)
            .args(["-i"])
            .arg(&wav_path)
            .args([
                "-t",
                "1",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libvpx",
                "-c:a",
                "libopus",
                "-shortest",
            ])
            .arg(&out_path)
            .status()
            .unwrap();
        assert!(st.success(), "ffmpeg failed generating {name}");
        std::fs::read(&out_path).unwrap()
    };

    let s0 = make_seg("seg0.webm", [220, 20, 20], 440.0);
    let s1 = make_seg("seg1.webm", [20, 200, 40], 660.0);
    let s2 = make_seg("seg2.webm", [30, 80, 220], 880.0);

    let take = a.start("webm");
    a.piece(&take, 0, &s0).unwrap();
    a.take(json!({"step":"segment","take":take}), &[]).unwrap();
    a.take(json!({"step":"piece","take":take,"at":0,"segment":1}), &s1)
        .unwrap();
    a.take(json!({"step":"segment","take":take}), &[]).unwrap();
    a.take(json!({"step":"piece","take":take,"at":0,"segment":2}), &s2)
        .unwrap();
    a.take(json!({"step":"keep","take":take}), &[]).unwrap();

    // The preview is taken after the first second, inside the middle (green) segment.
    let preview = image::open(folder_of(&a, &take).join("preview.webp"))
        .unwrap()
        .to_rgb8();
    assert_eq!(preview.width(), 480);
    let centre = preview.get_pixel(preview.width() / 2, preview.height() / 2).0;
    assert!(centre[1] > 100 && centre[0] < 100, "video preview frame was {centre:?}");

    let out_path = a.choose("assembled-3s.webm");
    let saved = a.take(json!({"step":"save","take":take}), &[]).unwrap();
    assert_eq!(saved["name"], "assembled-3s.webm");

    // Independently probe the assembled output: must be ~3.0s, not truncated to 1.0s.
    let probe = std::process::Command::new(&ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(&out_path)
        .output()
        .unwrap();
    assert!(probe.status.success());
    let dur: f64 = String::from_utf8_lossy(&probe.stdout).trim().parse().unwrap();
    assert!(
        (2.7..=3.4).contains(&dur),
        "expected ~3s assembled duration, got {dur}s"
    );

    let sample = |at: &str| -> [u8; 3] {
        let png = a.dir.path().join(format!("sample-{at}.png"));
        let st = std::process::Command::new(&ffmpeg)
            .args(["-y", "-v", "error", "-ss", at, "-i"])
            .arg(&out_path)
            .args(["-frames:v", "1"])
            .arg(&png)
            .status()
            .unwrap();
        assert!(st.success(), "could not decode a frame at {at}");
        let img = image::open(&png).unwrap().to_rgb8();
        img.get_pixel(img.width() / 2, img.height() / 2).0
    };
    let start = sample("0.2");
    assert!(
        start[0] > 140 && start[1] < 100,
        "start frame was not the first segment: {start:?}"
    );
    let middle = sample("1.2");
    assert!(
        middle[1] > 100 && middle[0] < 100,
        "middle frame was not the second segment: {middle:?}"
    );
    let end = sample("2.2");
    assert!(
        end[2] > 100 && end[0] < 120,
        "end frame was not the last segment: {end:?}"
    );

    // Simulate a missing middle segment and verify recovery reports lostSegments: [1].
    let take_dir = folder_of(&a, &take);
    std::fs::remove_file(take_dir.join("segment-0001.webm")).unwrap();
    let rec = a.take(json!({"step":"recover","take":take}), &[]).unwrap();
    assert_eq!(rec["lostSegments"], json!([1]));

    // A missing first segment is still recovered from the later ones.
    let gap = a.start("webm");
    a.piece(&gap, 0, &s0).unwrap();
    a.take(json!({"step":"segment","take":gap}), &[]).unwrap();
    a.take(json!({"step":"piece","take":gap,"at":0,"segment":1}), &s1)
        .unwrap();
    a.take(json!({"step":"segment","take":gap}), &[]).unwrap();
    a.take(json!({"step":"piece","take":gap,"at":0,"segment":2}), &s2)
        .unwrap();
    a.take(json!({"step":"keep","take":gap}), &[]).unwrap();
    let gap_dir = folder_of(&a, &gap);
    std::fs::remove_file(gap_dir.join("Screen recording.webm")).unwrap();
    let opened = a.take(json!({"step":"recover","take":gap}), &[]).unwrap();
    let lost = opened["lostSegments"].as_array().unwrap();
    assert!(lost.iter().any(|v| v.as_u64() == Some(0)), "{opened}");
    assert!(gap_dir.join("segment-0001.webm").is_file());
    assert!(gap_dir.join("segment-0002.webm").is_file());

    // Fake MP4 header (>128 bytes of garbage after ftyp) must fail recovery and keep the bytes.
    let bad = a.start("mp4");
    let mut garbage = b"\x00\x00\x00\x18ftypisom".to_vec();
    garbage.extend(vec![0xAB; 256]);
    a.piece(&bad, 0, &garbage).unwrap();
    assert!(a.take(json!({"step":"keep","take":bad}), &[]).is_err());
    assert!(folder_of(&a, &bad).join("Screen recording.mp4").is_file());
    assert!(a.take(json!({"step":"recover","take":bad}), &[]).is_err());
    assert!(folder_of(&a, &bad).join("Screen recording.mp4").is_file());
}

#[test]
fn opting_out_keeps_new_captures_in_the_working_folder_even_after_switching_back() {
    let a = App::new();
    let mut settings = a.call(json!({"do":"settings"}));
    settings["keepUnsaved"] = false.into();
    a.call(json!({"do":"setSettings","settings":settings}));
    let take = a.start("webm");
    assert!(!folder_of(&a, &take).exists());
    let shot = a.dir.path().join("test.png");
    RgbaImage::new(4, 3).save(&shot).unwrap();
    let photo = a.b.import_capture(&shot, "png", None).unwrap();
    let id = photo["take"].as_str().unwrap();
    assert!(!folder_of(&a, id).exists());
    settings["keepUnsaved"] = true.into();
    a.call(json!({"do":"setSettings","settings":settings}));
    a.piece(&take, 0, b"piece").unwrap();
    assert_eq!(a.take(json!({"step":"status"}), &[]).unwrap()["takesCount"], 2);
    assert_eq!(
        a.take(json!({"step":"list"}), &[]).unwrap().as_array().unwrap().len(),
        2
    );
    a.take(json!({"step":"drop","take":take,"release":true}), &[]).unwrap();
    a.take(json!({"step":"drop","take":id}), &[]).unwrap();
    assert!(shot.is_file());
}

#[test]
fn another_window_cannot_release_an_active_recording() {
    let a = App::new();
    let take = a.start("webm");
    let other = Broker::new(
        a.shell.clone(),
        Places {
            worker: Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/debug")
                .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX)),
            // Share the active recording in the cache while keeping each mailbox private.
            config: a.dir.path().join("other-config"),
            cache: a.dir.path().join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    assert!(other
        .take(&json!({"step":"drop","take":take,"release":true}).to_string(), &[])
        .is_err());
    a.piece(&take, 0, b"still recording").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let folder = folder_of(&a, &take);
        for p in [folder.parent().unwrap(), &folder.join("take.json")] {
            assert_eq!(std::fs::metadata(p).unwrap().permissions().mode() & 0o077, 0);
        }
    }
}

#[test]
fn a_damaged_extra_file_never_hides_the_main_file() {
    let a = App::new();
    let take = a.start("png");
    let img = RgbaImage::from_fn(4, 3, |_, _| Rgba([12, 34, 56, 255]));
    let mut png = Cursor::new(Vec::new());
    img.write_to(&mut png, ImageFormat::Png).unwrap();
    a.piece(&take, 0, png.get_ref()).unwrap();
    let folder = folder_of(&a, &take);
    std::fs::write(folder.join("details.json"), b"{not json").unwrap();
    std::fs::write(folder.join("parts.json"), b"[wrong]").unwrap();
    std::fs::write(folder.join("preview.webp"), b"broken").unwrap();

    let list = a.take(json!({"step":"list"}), &[]).unwrap();
    let entry = list.as_array().unwrap().iter().find(|x| x["take"] == take).unwrap();
    assert_eq!(entry["title"], "");
    assert_eq!(entry["tags"], json!([]));
    assert_eq!(entry["favourite"], false);
    assert_eq!(entry["parts"], json!([]));
    assert_eq!(entry["preview"], false);

    assert!(a
        .take(json!({"step":"notes","take":take,"kind":"details"}), &[])
        .is_err());
    assert!(a
        .take(json!({"step":"notes","take":take,"kind":"preview"}), &[])
        .is_err());
    let file = a.take(json!({"step":"keep","take":take}), &[]).unwrap();
    assert_eq!(file["name"], "Screen picture.png");
}

#[test]
fn a_name_with_a_path_is_refused() {
    let a = App::new();
    let take = a.start("png");
    for kind in [
        "../take.json",
        "../details.json",
        "parts/../../x",
        "..\\take.json",
        "other.json",
    ] {
        assert!(
            a.take(json!({"step":"note","take":take,"kind":kind,"body":{}}), &[])
                .is_err(),
            "{kind}"
        );
    }
    let bad_part = json!([{"kind":"screen","file":"../escape.webm","startMs":0,"durationMs":10}]);
    assert!(a
        .take(json!({"step":"note","take":take,"kind":"parts","body":bad_part}), &[])
        .is_err());
    assert!(folder_of(&a, &take).join("take.json").is_file());
    assert!(!a.dir.path().join("cache/captures/details.json").exists());
}

#[test]
fn discarding_a_take_removes_every_file_beside_its_manifest() {
    let a = App::new();
    let take = a.start("png");
    let details = json!({"version":1,"title":"Demo","tags":["a"],"favourite":true,"source":"capture"});
    a.take(json!({"step":"note","take":take,"kind":"details","body":details}), &[])
        .unwrap();
    let parts = json!([{"kind":"screen","file":"part-screen","startMs":0,"durationMs":100}]);
    a.take(json!({"step":"note","take":take,"kind":"parts","body":parts}), &[])
        .unwrap();
    let mut webp = b"RIFF".to_vec();
    webp.extend_from_slice(&[0, 0, 0, 0, b'W', b'E', b'B', b'P']);
    a.take(json!({"step":"note","take":take,"kind":"preview.webp"}), &webp)
        .unwrap();
    let folder = folder_of(&a, &take);
    for name in ["details.json", "parts.json", "preview.webp"] {
        assert!(folder.join(name).is_file(), "{name}");
    }
    a.take(json!({"step":"drop","take":take,"release":true}), &[]).unwrap();
    assert!(!folder.exists());
}

#[test]
fn take_json_keeps_the_same_fields_after_extra_files_are_saved() {
    let a = App::new();
    let take = a.start("png");
    let details = json!({"version":1,"title":"Demo","tags":["a"],"favourite":true,"source":"capture"});
    a.take(json!({"step":"note","take":take,"kind":"details","body":details}), &[])
        .unwrap();
    let file = folder_of(&a, &take).join("take.json");
    let manifest: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let mut keys: Vec<&str> = manifest.as_object().unwrap().keys().map(|k| k.as_str()).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "bookmarks",
            "bytes",
            "createdAt",
            "durationMs",
            "height",
            "label",
            "lostSegments",
            "made",
            "marksVersion",
            "runId",
            "savedName",
            "schema",
            "segmentRecords",
            "segments",
            "status",
            "take",
            "width",
        ]
    );
    assert_eq!(manifest["schema"], 2);
}

#[test]
fn extra_files_are_read_back_and_refuse_wrong_or_oversized_bodies() {
    let a = App::new();
    let take = a.start("png");
    let details = json!({"version":1,"title":"Demo","tags":["a"],"favourite":true,"source":"capture"});
    a.take(
        json!({"step":"note","take":take,"kind":"details"}),
        &serde_json::to_vec(&details).unwrap(),
    )
    .unwrap();
    assert_eq!(
        a.take(json!({"step":"notes","take":take,"kind":"details.json"}), &[])
            .unwrap(),
        details
    );
    assert!(a
        .take(
            json!({"step":"note","take":take,"kind":"details"}),
            b"{\"version\":1,\"tags\":\"no\"}"
        )
        .is_err());
    let huge = vec![b' '; (4 << 20) + 1];
    assert!(a
        .take(json!({"step":"note","take":take,"kind":"details"}), &huge)
        .is_err());
    let list = a.take(json!({"step":"list"}), &[]).unwrap();
    let entry = list.as_array().unwrap().iter().find(|x| x["take"] == take).unwrap();
    assert_eq!(entry["title"], "Demo");
    assert_eq!(entry["tags"], json!(["a"]));
    assert_eq!(entry["favourite"], true);
}

#[test]
fn a_finished_take_gets_a_480_wide_preview_and_a_damaged_one_is_repaired() {
    let a = App::new();
    let img = RgbaImage::from_fn(960, 540, |x, y| Rgba([(x / 4) as u8, (y / 4) as u8, 80, 255]));
    let mut png = Cursor::new(Vec::new());
    img.write_to(&mut png, ImageFormat::Png).unwrap();
    let take = a.start("png");
    a.piece(&take, 0, png.get_ref()).unwrap();
    a.take(json!({"step":"keep","take":take}), &[]).unwrap();
    let folder = folder_of(&a, &take);
    let preview = folder.join("preview.webp");
    let made = image::open(&preview).unwrap();
    assert_eq!((made.width(), made.height()), (480, 270));
    let listed = |a: &App| a.take(json!({"step":"list"}), &[]).unwrap();
    let entry = listed(&a)
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["take"] == take)
        .unwrap()
        .clone();
    assert_eq!(entry["preview"], true);

    // An older take without one gets it from the same request the page sends in the background.
    std::fs::remove_file(&preview).unwrap();
    let entry = listed(&a)
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["take"] == take)
        .unwrap()
        .clone();
    assert_eq!(entry["preview"], false);
    a.take(json!({"step":"preview","take":take}), &[]).unwrap();
    let made = image::open(&preview).unwrap();
    assert_eq!((made.width(), made.height()), (480, 270));

    // A damaged preview is not listed as a picture, and the repair replaces it.
    std::fs::write(&preview, b"broken").unwrap();
    let entry = listed(&a)
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["take"] == take)
        .unwrap()
        .clone();
    assert_eq!(entry["preview"], false);
    assert!(a.b.preview(&format!("take/{take}/preview"), None, false).is_none());
    a.take(json!({"step":"preview","take":take}), &[]).unwrap();
    let made = image::open(&preview).unwrap();
    assert_eq!((made.width(), made.height()), (480, 270));
    let served = a.b.preview(&format!("take/{take}/preview"), None, false).unwrap();
    assert_eq!(served.mime, "image/webp");
    assert!(&served.data[..4] == b"RIFF" && &served.data[8..12] == b"WEBP");
}

#[test]
fn a_take_preview_is_served_by_id_and_a_made_up_id_gives_nothing() {
    let a = App::new();
    let take = a.start("png");
    let mut webp = b"RIFF".to_vec();
    webp.extend_from_slice(&[0, 0, 0, 0, b'W', b'E', b'B', b'P']);
    a.take(json!({"step":"note","take":take,"kind":"preview.webp"}), &webp)
        .unwrap();
    let served =
        a.b.preview(&format!("take/{take}/preview"), None, false)
            .expect("take preview");
    assert_eq!(served.mime, "image/webp");
    assert_eq!(served.data, webp);
    assert!(a
        .b
        .preview("take/00000000000000000000000000000000/preview", None, false)
        .is_none());
    assert!(a.b.preview("take/not-a-take/preview", None, false).is_none());
}

#[test]
fn details_and_words_are_kept_listed_and_every_words_file_can_be_forgotten() {
    let a = App::new();
    let mut takes = Vec::new();
    for _ in 0..2 {
        let take = a.start("png");
        let img = RgbaImage::from_fn(8, 6, |x, y| Rgba([(x * 20) as u8, (y * 20) as u8, 90, 255]));
        let mut png = Cursor::new(Vec::new());
        img.write_to(&mut png, ImageFormat::Png).unwrap();
        a.piece(&take, 0, png.get_ref()).unwrap();
        a.take(json!({"step":"keep","take":take}), &[]).unwrap();
        takes.push(take);
    }
    let first = &takes[0];
    let second = &takes[1];
    let details = json!({"version":1,"title":"Invoice","tags":["work"],"favourite":true,"source":"capture"});
    a.take(json!({"step":"note","take":first,"kind":"details","body":details}), &[])
        .unwrap();
    let words = json!({"page":0,"words":[{"text":"Invoice"},{"text":"48213"}]});
    for take in &takes {
        a.take(json!({"step":"note","take":take,"kind":"words","body":words}), &[])
            .unwrap();
    }
    let list = a.take(json!({"step":"list"}), &[]).unwrap();
    let entry = list.as_array().unwrap().iter().find(|x| x["take"] == *first).unwrap();
    assert_eq!(entry["title"], "Invoice");
    assert_eq!(entry["tags"], json!(["work"]));
    assert_eq!(entry["favourite"], true);
    assert_eq!(entry["words"], true);
    let entry = list.as_array().unwrap().iter().find(|x| x["take"] == *second).unwrap();
    assert_eq!(entry["words"], true);

    assert_eq!(
        a.take(json!({"step":"notes","take":first,"kind":"words"}), &[])
            .unwrap(),
        words
    );
    let opened = a.take(json!({"step":"picture","take":first}), &[]).unwrap();
    assert_eq!(opened["name"], "Screen picture.png");
    // A words file accepts text lines and refuses a malformed value.
    a.take(
        json!({"step":"note","take":first,"kind":"words","body":["Invoice","48213"]}),
        &[],
    )
    .unwrap();
    assert!(a
        .take(
            json!({"step":"note","take":first,"kind":"words","body":{"words":"no"}}),
            &[]
        )
        .is_err());

    // A recording has no picture for the text reader.
    let movie = a.start("webm");
    a.piece(&movie, 0, WEBM).unwrap();
    assert!(a.take(json!({"step":"picture","take":movie}), &[]).is_err());

    let removed = a.take(json!({"step":"forgetwords"}), &[]).unwrap();
    assert_eq!(removed, 2);
    for take in &takes {
        let folder = folder_of(&a, take);
        assert!(!folder.join("words.json").exists());
    }
    assert!(folder_of(&a, first).join("details.json").is_file());
    assert_eq!(a.take(json!({"step":"forgetwords"}), &[]).unwrap(), 0);
    let list = a.take(json!({"step":"list"}), &[]).unwrap();
    assert!(list.as_array().unwrap().iter().all(|entry| entry["words"] == false));
}

#[test]
fn a_word_read_from_a_made_up_picture_is_kept_for_search() {
    let a = App::new();
    let mut d = ff_pdf::Doc::blank();
    let page = ff_pdf::pages::blank_page(&mut d, 595.0, 300.0, None).unwrap();
    d.set_pages(&[page]).unwrap();
    ff_pdf::draw::add_text(
        &mut d,
        0,
        &ff_core::Area {
            x: 60.0,
            y: 90.0,
            w: 470.0,
            h: 70.0,
        },
        "Invoice 48213",
        36.0,
        "#000000",
        true,
    )
    .unwrap();
    let rendered = ff_pdf::Pdfium::get()
        .unwrap()
        .open(d.save().unwrap(), None)
        .unwrap()
        .render(0, 200.0)
        .unwrap();
    let mut png = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(rendered)
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();
    let take = a.start("png");
    a.piece(&take, 0, png.get_ref()).unwrap();
    a.take(json!({"step":"keep","take":take}), &[]).unwrap();

    let opened = a.take(json!({"step":"picture","take":take}), &[]).unwrap();
    let page = a.call(json!({
        "do":"recognise",
        "handle":opened["handle"],
        "page":0,
        "languages":["eng"],
        "profile":"any"
    }));
    let said = page["words"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|w| w["text"].as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    assert!(said.contains("invoice") || said.contains("48213"), "{said}");
    a.take(json!({"step":"note","take":take,"kind":"words","body":page}), &[])
        .unwrap();
    let list = a.take(json!({"step":"list"}), &[]).unwrap();
    let entry = list.as_array().unwrap().iter().find(|x| x["take"] == take).unwrap();
    assert_eq!(entry["words"], true);
    let stored = a.take(json!({"step":"notes","take":take,"kind":"words"}), &[]).unwrap();
    assert_eq!(
        stored["words"].as_array().unwrap().len(),
        page["words"].as_array().unwrap().len()
    );
}

fn made_png() -> Vec<u8> {
    let img = RgbaImage::from_fn(4, 3, |_, _| Rgba([20, 40, 60, 255]));
    let mut png = Cursor::new(Vec::new());
    img.write_to(&mut png, ImageFormat::Png).unwrap();
    png.into_inner()
}

fn save_png(a: &App, name: &str) -> String {
    let take = a.start("png");
    a.piece(&take, 0, &made_png()).unwrap();
    let to = a.choose(name);
    a.take(json!({"step":"save","take":take}), &[]).unwrap();
    assert!(to.is_file());
    take
}

fn set_created(a: &App, take: &str, at: u64) {
    let path = folder_of(a, take).join("take.json");
    let mut manifest: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    manifest["createdAt"] = json!(at);
    std::fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
}

#[test]
fn a_favourite_survives_clean_up_and_unsaved_or_active_takes_stay() {
    let a = App::new();
    let favourite = save_png(&a, "favourite.png");
    let plain = save_png(&a, "plain.png");
    let details = json!({"version":1,"title":"Keep me","tags":[],"favourite":true,"source":"capture"});
    a.take(
        json!({"step":"note","take":favourite,"kind":"details","body":details}),
        &[],
    )
    .unwrap();
    let unsaved = a.start("png");
    a.piece(&unsaved, 0, &made_png()).unwrap();
    a.take(json!({"step":"keep","take":unsaved}), &[]).unwrap();
    let active = a.start("webm");
    a.piece(&active, 0, WEBM).unwrap();
    for take in [&favourite, &plain, &unsaved, &active] {
        set_created(&a, take, 1);
    }
    assert_eq!(
        a.take(json!({"step":"cleanpreview","days":0}), &[]).unwrap()["items"],
        json!([])
    );
    let preview = a.take(json!({"step":"cleanpreview","days":7}), &[]).unwrap();
    let listed: Vec<_> = preview["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["take"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(listed, vec![plain.clone()], "{preview}");

    let cleaned = a.take(json!({"step":"clean","days":7}), &[]).unwrap();
    assert_eq!(cleaned["removed"], 1);
    assert!(!folder_of(&a, &plain).exists());
    assert!(folder_of(&a, &favourite).join("details.json").is_file());
    assert!(folder_of(&a, &unsaved).is_dir());
    assert!(folder_of(&a, &active).is_dir());
    let list = a.take(json!({"step":"list"}), &[]).unwrap();
    let takes: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["take"].as_str().unwrap().to_owned())
        .collect();
    assert!(takes.contains(&favourite));
    assert!(takes.contains(&unsaved));
    assert!(takes.contains(&active));
    assert!(!takes.contains(&plain));
}

#[test]
fn undo_brings_back_every_file_and_a_restart_removes_leftover_discards() {
    let a = App::new();
    let take = a.start("png");
    a.piece(&take, 0, &made_png()).unwrap();
    a.take(json!({"step":"keep","take":take}), &[]).unwrap();
    let details = json!({"version":1,"title":"Undo me","tags":["x"],"favourite":false,"source":"capture"});
    a.take(json!({"step":"note","take":take,"kind":"details","body":details}), &[])
        .unwrap();
    let parts = json!([{"kind":"screen","file":"part-screen","startMs":0,"durationMs":100}]);
    a.take(json!({"step":"note","take":take,"kind":"parts","body":parts}), &[])
        .unwrap();
    let mut webp = b"RIFF".to_vec();
    webp.extend_from_slice(&[0, 0, 0, 0, b'W', b'E', b'B', b'P']);
    a.take(json!({"step":"note","take":take,"kind":"preview.webp"}), &webp)
        .unwrap();
    let folder = folder_of(&a, &take);
    let names = [
        "Screen picture.png",
        "take.json",
        "details.json",
        "parts.json",
        "preview.webp",
    ];
    let before: Vec<Vec<u8>> = names
        .iter()
        .map(|name| std::fs::read(folder.join(name)).unwrap())
        .collect();

    a.take(json!({"step":"drop","take":take}), &[]).unwrap();
    assert!(!folder.exists());
    let discarded = folder.parent().unwrap().join("discarded").join(format!("take-{take}"));
    for name in names {
        assert!(discarded.join(name).is_file(), "{name}");
    }
    assert!(a
        .take(json!({"step":"list"}), &[])
        .unwrap()
        .as_array()
        .unwrap()
        .is_empty());

    a.take(json!({"step":"restore","take":take}), &[]).unwrap();
    assert!(!discarded.exists());
    for (name, bytes) in names.iter().zip(before.iter()) {
        assert_eq!(&std::fs::read(folder.join(name)).unwrap(), bytes, "{name}");
    }
    assert_eq!(
        a.take(json!({"step":"list"}), &[]).unwrap().as_array().unwrap().len(),
        1
    );

    a.take(json!({"step":"drop","take":take}), &[]).unwrap();
    let purged = a.take(json!({"step":"purge"}), &[]).unwrap();
    assert_eq!(purged["removed"], 1);
    assert!(!discarded.exists());

    // A discard left waiting when the app closed is removed at the next start.
    let last = a.start("png");
    a.piece(&last, 0, &made_png()).unwrap();
    a.take(json!({"step":"drop","take":last,"release":true}), &[]).unwrap();
    let left = folder.parent().unwrap().join("discarded").join(format!("take-{last}"));
    assert!(left.is_dir());
    let _restarted = Broker::new(
        a.shell.clone(),
        Places {
            worker: Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/debug")
                .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX)),
            config: a.dir.path().join("restart-config"),
            cache: a.dir.path().join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    assert!(!left.exists());
}

#[test]
fn a_take_being_recorded_is_not_discarded_from_another_window() {
    let a = App::new();
    let take = a.start("webm");
    let other = Broker::new(
        a.shell.clone(),
        Places {
            worker: Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/debug")
                .join(format!("quirehut-worker{}", std::env::consts::EXE_SUFFIX)),
            config: a.dir.path().join("other-config"),
            cache: a.dir.path().join("cache"),
            version: "test".into(),
        },
    )
    .unwrap();
    assert!(other
        .take(&json!({"step":"drop","take":take}).to_string(), &[])
        .is_err());
    assert!(other
        .take(&json!({"step":"drop","take":take,"release":true}).to_string(), &[])
        .is_err());
    a.piece(&take, 0, b"still recording").unwrap();
    assert!(folder_of(&a, &take).join("Screen recording.webm").is_file());
    assert!(!folder_of(&a, &take)
        .parent()
        .unwrap()
        .join("discarded")
        .join(format!("take-{take}"))
        .exists());
}

#[test]
fn a_native_take_is_checked_before_it_is_finished() {
    let a = App::new();
    let (take, folder) = a.b.begin_native_take("png", Some("Native".into())).unwrap();
    assert!(a.b.finish_native_take(&take, vec![]).is_err());
    let img = RgbaImage::from_fn(4, 3, |_, _| Rgba([1, 2, 3, 255]));
    img.save(folder.join("Screen picture.png")).unwrap();
    let done = a.b.finish_native_take(&take, vec![]).unwrap();
    assert_eq!(done["take"], take);
    assert_eq!(done["width"], 4);
    assert_eq!(done["height"], 3);
    assert_eq!(
        a.take(json!({"step":"notes","take":take,"kind":"details"}), &[])
            .unwrap(),
        Value::Null
    );
}

#[test]
fn marks_and_solid_covers_apply_to_save_copy_preview_words_and_flatten() {
    let a = App::new();
    let secret_rgb = [213u8, 37, 149];
    let mut img = RgbaImage::from_pixel(64, 48, Rgba([255, 255, 255, 255]));
    for y in 12..28 {
        for x in 16..44 {
            img.put_pixel(x, y, Rgba([secret_rgb[0], secret_rgb[1], secret_rgb[2], 255]));
        }
    }
    let mut raw_png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut raw_png), image::ImageFormat::Png)
        .unwrap();

    let (take, folder) = a.b.begin_native_take("png", Some("Secret".into())).unwrap();
    std::fs::write(folder.join("Screen picture.png"), &raw_png).unwrap();
    a.b.finish_native_take(&take, vec![]).unwrap();

    // Seed old recognised text that must be purged as soon as marks are saved.
    a.take(
        json!({"step":"note","take":take,"kind":"words","body":{"page":0,"words":[{"text":"TOP-SECRET-TOKEN"}]}}),
        &[],
    )
    .unwrap();
    assert!(folder.join("words.json").is_file());

    // Save a solid black cover through the real note/marks command.
    let plan = json!({
        "version": 1,
        "width": 64,
        "height": 48,
        "operations": [{
            "op": "obscure",
            "areas": [{ "x": 16, "y": 12, "w": 28, "h": 16 }],
            "mode": "opaque",
            "colour": "#000000"
        }]
    });
    a.take(json!({"step":"note","take":take,"kind":"marks","body":plan}), &[])
        .unwrap();

    // Old recognised words must be removed immediately.
    assert!(!folder.join("words.json").exists(), "stale words.json survived marks");

    // 1. Save result checked by an independent PNG decoder.
    let saved_path = a.choose("redacted.png");
    a.take(json!({"step":"save","take":take,"name":"redacted.png"}), &[])
        .unwrap();
    let saved = image::open(&saved_path).unwrap().to_rgba8();
    for (x, y, px) in saved.enumerate_pixels() {
        assert_ne!(
            [px[0], px[1], px[2]],
            secret_rgb,
            "secret pixel leaked in saved PNG at ({x}, {y})"
        );
    }
    assert_eq!(saved.get_pixel(25, 20).0, [0, 0, 0, 255]);

    // 2. Copy result (real RGBA pixels copied to clipboard) checked independently.
    a.take(json!({"step":"copy","take":take,"file":false}), &[]).unwrap();
    let copied = a
        .shell
        .copied_picture
        .lock()
        .unwrap()
        .clone()
        .expect("copied pixels missing");
    assert_eq!((copied.0, copied.1), (64, 48));
    for chunk in copied.2.as_chunks::<4>().0 {
        assert_ne!(
            [chunk[0], chunk[1], chunk[2]],
            secret_rgb,
            "secret pixel leaked in copy"
        );
    }

    // 3. Preview/thumbnail (used by library, card and pin) checked independently.
    a.take(json!({"step":"preview","take":take}), &[]).unwrap();
    let preview_path = folder.join("preview.webp");
    assert!(preview_path.is_file());
    let preview = image::open(&preview_path).unwrap().to_rgba8();
    for px in preview.pixels() {
        assert!(
            px[0].abs_diff(secret_rgb[0]) > 25
                || px[1].abs_diff(secret_rgb[1]) > 25
                || px[2].abs_diff(secret_rgb[2]) > 25,
            "secret colour leaked into preview.webp: {:?}",
            px.0
        );
    }

    // 4. Corrupt marks.json MUST fail closed — never fall back to the unmarked original.
    std::fs::write(folder.join("marks.json"), b"{corrupt json").unwrap();
    assert!(a
        .take(json!({"step":"save","take":take,"name":"should-fail.png"}), &[])
        .is_err());
    assert!(a.take(json!({"step":"copy","take":take,"file":false}), &[]).is_err());
    assert!(a.take(json!({"step":"picture","take":take}), &[]).is_err());

    // 5. Restore valid marks.json, then permanently flatten ("Remove hidden parts for good").
    std::fs::write(folder.join("marks.json"), serde_json::to_vec(&plan).unwrap()).unwrap();
    a.take(json!({"step":"flatten","take":take}), &[]).unwrap();
    assert!(
        !folder.join("marks.json").exists(),
        "marks.json should be gone after flatten"
    );
    assert!(
        !folder.join("marked.png").exists(),
        "marked.png should be gone after flatten"
    );
    assert!(
        !folder.join("words.json").exists(),
        "words.json should be gone after flatten"
    );
    let orig = image::open(folder.join("Screen picture.png")).unwrap().to_rgba8();
    for (x, y, px) in orig.enumerate_pixels() {
        assert_ne!(
            [px[0], px[1], px[2]],
            secret_rgb,
            "secret pixel survived permanent flatten at ({x}, {y})"
        );
    }
}

#[test]
fn marks_at_2880x1800_cover_every_exit_reject_wrong_size_and_block_late_words() {
    let a = App::new();
    let (full_w, full_h) = (2880u32, 1800u32);
    let secret_rgb = [213u8, 37, 149];
    let (sx, sy, sw, sh) = (1440u32, 900u32, 480u32, 300u32);

    let mut img = RgbaImage::from_pixel(full_w, full_h, Rgba([255, 255, 255, 255]));
    for y in sy..(sy + sh) {
        for x in sx..(sx + sw) {
            img.put_pixel(x, y, Rgba([secret_rgb[0], secret_rgb[1], secret_rgb[2], 255]));
        }
    }
    let mut raw_png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut raw_png), image::ImageFormat::Png)
        .unwrap();

    let (take, folder) = a.b.begin_native_take("png", Some("HiRes".into())).unwrap();
    std::fs::write(folder.join("Screen picture.png"), &raw_png).unwrap();
    a.b.finish_native_take(&take, vec![]).unwrap();

    let count_secret =
        |buf: &RgbaImage| -> usize { buf.pixels().filter(|px| [px[0], px[1], px[2]] == secret_rgb).count() };

    // Original route serves full 2880x1800 unmarked image for MarkView editing.
    let orig_reply = a.b.preview(&format!("take/{take}/original"), None, false).unwrap();
    let orig_img = image::load_from_memory(&orig_reply.data).unwrap().to_rgba8();
    assert_eq!(orig_img.dimensions(), (full_w, full_h));
    assert_eq!(count_secret(&orig_img), (sw * sh) as usize);

    // Reject preview-sized (480x300) and dimension-less MarkPlans on note.
    let preview_sized = json!({
        "version": 1,
        "width": 480,
        "height": 300,
        "operations": [{
            "op": "obscure",
            "areas": [{ "x": 240, "y": 150, "w": 80, "h": 50 }],
            "mode": "opaque",
            "colour": "#000000"
        }]
    });
    assert!(a
        .take(
            json!({"step":"note","take":take,"kind":"marks","body":preview_sized}),
            &[]
        )
        .is_err());

    let missing_size = json!({
        "version": 1,
        "operations": [{
            "op": "obscure",
            "areas": [{ "x": sx, "y": sy, "w": sw, "h": sh }],
            "mode": "opaque",
            "colour": "#000000"
        }]
    });
    assert!(a
        .take(
            json!({"step":"note","take":take,"kind":"marks","body":missing_size}),
            &[]
        )
        .is_err());

    // Save correctly dimensioned marks matching the real 2880x1800 picture.
    let valid_plan = json!({
        "version": 1,
        "width": full_w,
        "height": full_h,
        "operations": [{
            "op": "obscure",
            "areas": [{ "x": sx, "y": sy, "w": sw, "h": sh }],
            "mode": "opaque",
            "colour": "#000000"
        }]
    });
    let note_reply = a
        .take(json!({"step":"note","take":take,"kind":"marks","body":valid_plan}), &[])
        .unwrap();
    let version = note_reply["marksVersion"].as_u64().expect("marksVersion missing");
    assert!(version >= 1);

    // A pin that is open asks for the picture again at once, before anything was saved or copied.
    let at_once =
        a.b.preview(&format!("take/{take}/picture"), None, false)
            .expect("no covered picture right after the marks were saved");
    let at_once = image::load_from_memory(&at_once.data).unwrap().to_rgba8();
    assert_eq!(at_once.dimensions(), (full_w, full_h));
    assert_eq!(count_secret(&at_once), 0);

    // Late OCR words from before marksVersion change (or missing version) MUST be refused.
    assert!(a
        .take(
            json!({"step":"note","take":take,"kind":"words","body":{"marksVersion":0,"page":0,"words":[{"text":"LATE-SECRET"}]}}),
            &[],
        )
        .is_err());
    assert!(a
        .take(
            json!({"step":"note","take":take,"kind":"words","body":{"page":0,"words":[{"text":"UNVERSIONED-SECRET"}]}}),
            &[],
        )
        .is_err());
    assert!(!folder.join("words.json").exists());

    // 1. Save result: full 2880x1800, 0 secret pixels, cover at exact location.
    let saved_path = a.choose("hires-redacted.png");
    a.take(json!({"step":"save","take":take,"name":"hires-redacted.png"}), &[])
        .unwrap();
    let saved = image::open(&saved_path).unwrap().to_rgba8();
    assert_eq!(saved.dimensions(), (full_w, full_h));
    assert_eq!(count_secret(&saved), 0);
    assert_eq!(saved.get_pixel(sx + 10, sy + 10).0, [0, 0, 0, 255]);
    assert_eq!(saved.get_pixel(100, 100).0, [255, 255, 255, 255]);

    // 2. Copy result: full 2880x1800 RGBA, 0 secret pixels.
    a.take(json!({"step":"copy","take":take,"file":false}), &[]).unwrap();
    let copied = a.shell.copied_picture.lock().unwrap().clone().unwrap();
    assert_eq!((copied.0, copied.1), (full_w, full_h));
    let copied_img = RgbaImage::from_raw(copied.0, copied.1, copied.2).unwrap();
    assert_eq!(count_secret(&copied_img), 0);

    // 3. Pin / full picture route: SHARP 2880x1800 (NOT 480 px preview!), 0 secret pixels.
    let pin_reply = a.b.preview(&format!("take/{take}/picture"), None, false).unwrap();
    assert_eq!(pin_reply.mime, "image/png");
    let pin_img = image::load_from_memory(&pin_reply.data).unwrap().to_rgba8();
    assert_eq!(pin_img.dimensions(), (full_w, full_h));
    assert_eq!(count_secret(&pin_img), 0);

    // 4. Frame result: framed copy has 0 secret pixels.
    a.take(
        json!({
            "step": "frame",
            "take": take,
            "copy": true,
            "operation": {
                "op": "frame",
                "background": "#112233",
                "padding": 0.02,
                "corner": 0.0,
                "shadow": false,
                "shape": "rectangle"
            }
        }),
        &[],
    )
    .unwrap();
    let framed = a.shell.copied_picture.lock().unwrap().clone().unwrap();
    assert!(framed.0 > full_w && framed.1 > full_h);
    let framed_img = RgbaImage::from_raw(framed.0, framed.1, framed.2).unwrap();
    assert_eq!(count_secret(&framed_img), 0);

    // 5. Preview thumbnail: 0 secret colour pixels.
    a.take(json!({"step":"preview","take":take}), &[]).unwrap();
    let preview = image::open(folder.join("preview.webp")).unwrap().to_rgba8();
    assert_eq!(
        preview
            .pixels()
            .filter(|px| px[0].abs_diff(secret_rgb[0]) <= 25
                && px[1].abs_diff(secret_rgb[1]) <= 25
                && px[2].abs_diff(secret_rgb[2]) <= 25)
            .count(),
        0
    );

    // 6. On-disk tampered marks.json with wrong or missing size MUST fail closed everywhere.
    for bad in [preview_sized, missing_size] {
        std::fs::write(folder.join("marks.json"), serde_json::to_vec(&bad).unwrap()).unwrap();
        assert!(a
            .take(json!({"step":"save","take":take,"name":"bad.png"}), &[])
            .is_err());
        assert!(a.take(json!({"step":"copy","take":take,"file":false}), &[]).is_err());
        assert!(a.take(json!({"step":"picture","take":take}), &[]).is_err());
        assert!(a.b.preview(&format!("take/{take}/picture"), None, false).is_none());
        assert!(a.b.preview(&format!("take/{take}/preview"), None, false).is_none());
    }
}
