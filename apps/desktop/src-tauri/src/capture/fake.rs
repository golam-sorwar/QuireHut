//! A synthetic capture engine for debug builds. It writes a moving test picture, two tones,
//! a pointer track and click samples, so every part of a native take can be exercised offline.
use super::engine::{self, Engine, Running, Still};
use ff_core::capture::{
    CaptureAbilities, CaptureAbility, CaptureSource, CaptureSourceKind, CaptureState, KeyEntry, PointerEntry,
    PointerMode, RecordAsk, RecordState, SoundDevice, StillAsk, TakePart, TakePartKind,
};
use ff_core::{FfError, Result};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 360;
const FPS_MAX: u32 = 60;

#[derive(Debug, Default, Clone, Copy)]
pub struct Fake;

fn yes() -> CaptureAbility {
    engine::ability(CaptureState::Yes, "ready")
}

fn no() -> CaptureAbility {
    engine::ability(CaptureState::No, "not simulated")
}

fn source() -> CaptureSource {
    CaptureSource {
        id: "fake-screen".into(),
        kind: CaptureSourceKind::Screen,
        name: "Fake screen".into(),
        width: WIDTH,
        height: HEIGHT,
        scale: 1.0,
        x: 0,
        y: 0,
    }
}

impl Engine for Fake {
    fn abilities(&self) -> CaptureAbilities {
        CaptureAbilities {
            screens: yes(),
            windows: no(),
            area: yes(),
            computer_sound: yes(),
            microphone: yes(),
            camera: no(),
            separate_pointer: yes(),
            clicks: yes(),
            keys: no(),
            hide_own_windows: yes(),
            shortcuts: no(),
            scroll: no(),
            most_fps: FPS_MAX,
            most_height: HEIGHT,
        }
    }

    fn sources(&self) -> Result<Vec<CaptureSource>> {
        let source = source();
        source.check()?;
        Ok(vec![source])
    }

    fn microphones(&self) -> Result<Vec<SoundDevice>> {
        Ok(vec![SoundDevice {
            id: "fake-microphone".into(),
            name: "Fake microphone".into(),
            is_default: true,
        }])
    }

    fn stills(&self, ask: &StillAsk) -> Result<Vec<Still>> {
        if let Some(wanted) = &ask.source {
            if wanted != "fake-screen" {
                return Err(FfError::invalid("unknown capture source"));
            }
        }
        let mut full = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let red = (240..400).contains(&x) && (150..210).contains(&y);
                if red {
                    full.extend_from_slice(&[255, 0, 0, 255]);
                } else {
                    full.extend_from_slice(&[13, 92, 54, 255]);
                }
            }
        }
        let source = source();
        let Some(area) = &ask.area else {
            return Ok(vec![Still {
                source,
                width: WIDTH,
                height: HEIGHT,
                rgba: full,
            }]);
        };
        if !area.x.is_finite()
            || !area.y.is_finite()
            || !area.w.is_finite()
            || !area.h.is_finite()
            || area.w <= 0.0
            || area.h <= 0.0
        {
            return Err(FfError::invalid("the selected area is empty"));
        }
        let x = (area.x.max(0.0) as u32).min(WIDTH);
        let y = (area.y.max(0.0) as u32).min(HEIGHT);
        let w = (area.w as u32).min(WIDTH - x);
        let h = (area.h as u32).min(HEIGHT - y);
        if w == 0 || h == 0 {
            return Err(FfError::invalid("the selected area is empty"));
        }
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            let start = ((row * WIDTH + x) * 4) as usize;
            let end = start + (w * 4) as usize;
            rgba.extend_from_slice(&full[start..end]);
        }
        let mut cropped = source;
        cropped.kind = CaptureSourceKind::Area;
        cropped.width = w;
        cropped.height = h;
        cropped.x = x as i32;
        cropped.y = y as i32;
        Ok(vec![Still {
            source: cropped,
            width: w,
            height: h,
            rgba,
        }])
    }

    fn record(&self, ask: &RecordAsk, folder: &Path) -> Result<Box<dyn Running>> {
        ask.check()?;
        if let Some(wanted) = &ask.source {
            if wanted != "fake-screen" {
                return Err(FfError::invalid("unknown capture source"));
            }
        }
        if !folder.is_dir() {
            return Err(FfError::invalid("the take folder is not available"));
        }
        Ok(Box::new(FakeRunning {
            ask: ask.clone(),
            folder: folder.to_path_buf(),
            accumulated: Duration::ZERO,
            active_since: Some(Instant::now()),
            paused: false,
            muted: false,
        }))
    }
}

struct FakeRunning {
    ask: RecordAsk,
    folder: PathBuf,
    accumulated: Duration,
    active_since: Option<Instant>,
    paused: bool,
    muted: bool,
}

impl FakeRunning {
    fn elapsed_ms(&self) -> u64 {
        let extra = self
            .active_since
            .map(|at| at.elapsed().as_millis().min(u128::from(u64::MAX)) as u64)
            .unwrap_or(0);
        let done = self.accumulated.as_millis().min(u128::from(u64::MAX)) as u64;
        done.saturating_add(extra)
    }
}

fn media_program() -> PathBuf {
    let exe = format!("quirehut-ffmpeg{}", std::env::consts::EXE_SUFFIX);
    if let Ok(current) = std::env::current_exe() {
        for dir in current.ancestors().skip(1).take(6) {
            for candidate in [
                dir.join(&exe),
                dir.join("engines").join(&exe),
                dir.join("vendor").join("ffmpeg").join(&exe),
            ] {
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    let bundled = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../vendor/ffmpeg")
        .join(&exe);
    if bundled.is_file() {
        bundled
    } else {
        PathBuf::from(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" })
    }
}

fn put_file(temp: &Path, target: &Path) -> Result<()> {
    if fs::rename(temp, target).is_ok() {
        return Ok(());
    }
    if target.exists() {
        let _ = fs::remove_file(target);
    }
    fs::rename(temp, target).map_err(FfError::from)
}

fn write_moving_picture(folder: &Path, fps: u32, duration_ms: u64) -> Result<()> {
    let fps = fps.clamp(1, FPS_MAX);
    let ms = duration_ms.clamp(200, 4_000);
    let frames = ((fps as u64 * ms + 999) / 1000).max(1) as usize;
    let temp = folder.join(".fake-screen.mp4");
    let target = folder.join("Screen recording.mp4");
    let mut child = Command::new(media_program())
        .args([
            "-v",
            "error",
            "-nostdin",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &format!("{WIDTH}x{HEIGHT}"),
            "-r",
            &fps.to_string(),
            "-i",
            "pipe:0",
            "-c:v",
            "mpeg4",
            "-q:v",
            "5",
            "-pix_fmt",
            "yuv420p",
            "-an",
            "-movflags",
            "+faststart",
        ])
        .arg(&temp)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FfError::invalid("fake recording needs ffmpeg"))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| FfError::invalid("fake recording needs ffmpeg"))?;
    let mut frame = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for index in 0..frames {
        frame.clear();
        let t = index as f32 / fps as f32;
        let box_x = ((t * 180.0) as i32).rem_euclid((WIDTH as i32) - 80) as u32;
        let box_y = ((t * 90.0) as i32).rem_euclid((HEIGHT as i32) - 60) as u32;
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                if (box_x..box_x + 80).contains(&x) && (box_y..box_y + 60).contains(&y) {
                    frame.extend_from_slice(&[230, 36, 36, 255]);
                } else if y < 24 {
                    frame.extend_from_slice(&[24, 32, 48, 255]);
                } else {
                    frame.extend_from_slice(&[13, 92, 54, 255]);
                }
            }
        }
        if stdin.write_all(&frame).is_err() {
            break;
        }
    }
    drop(stdin);
    let status = child
        .wait()
        .map_err(|_| FfError::damaged("the fake picture could not be made"))?;
    let ok = status.success() && fs::metadata(&temp).is_ok_and(|m| m.len() > 0);
    if !ok {
        let _ = fs::remove_file(&temp);
        return Err(FfError::damaged("the fake picture could not be made"));
    }
    put_file(&temp, &target)?;
    Ok(())
}

fn write_tone(folder: &Path, name: &str, hertz: f32, duration_ms: u64) -> Result<()> {
    const RATE: u32 = 48_000;
    let ms = duration_ms.clamp(100, 10_000);
    let samples = ((RATE as u64 * ms) / 1000) as usize;
    let data_len = samples * 2;
    let mut bytes = Vec::with_capacity(44 + data_len);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36u32.saturating_add(data_len as u32)).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&RATE.to_le_bytes());
    bytes.extend_from_slice(&(RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(data_len as u32).to_le_bytes());
    for i in 0..samples {
        let t = i as f32 / RATE as f32;
        let sample = (t * hertz * std::f32::consts::TAU).sin() * 0.2;
        let value = (sample * f32::from(i16::MAX)) as i16;
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    let temp = folder.join(format!(".{name}"));
    let target = folder.join(name);
    fs::write(&temp, bytes)?;
    put_file(&temp, &target)
}

fn write_pointer_track(folder: &Path, duration_ms: u64, with_clicks: bool) -> Result<()> {
    let mut entries = Vec::new();
    let span = duration_ms.clamp(100, 60_000);
    let mut ms = 0u64;
    while ms <= span && entries.len() < 1_000 {
        let turn = (ms / 100) as f32 * 0.15;
        let x = 0.5 + 0.4 * turn.cos();
        let y = 0.5 + 0.3 * turn.sin();
        entries.push(PointerEntry {
            ms,
            x: x.clamp(0.0, 1.0),
            y: y.clamp(0.0, 1.0),
            shown: true,
            shape: "arrow".into(),
            pressed: with_clicks && ((ms / 100) % 5 == 2 || (span < 500 && ms == 100)),
        });
        ms += 100;
    }
    let body = serde_json::to_vec(&entries).map_err(|_| FfError::invalid("the pointer track is not valid"))?;
    fs::write(folder.join("pointer.json"), body)?;
    Ok(())
}

fn write_keys(folder: &Path, duration_ms: u64) -> Result<()> {
    let entries = vec![
        KeyEntry {
            ms: 0,
            text: "a".into(),
            shown: true,
        },
        KeyEntry {
            ms: duration_ms.min(500),
            text: "Enter".into(),
            shown: true,
        },
    ];
    let body = serde_json::to_vec(&entries).map_err(|_| FfError::invalid("the key track is not valid"))?;
    fs::write(folder.join("keys.json"), body)?;
    Ok(())
}

impl Running for FakeRunning {
    fn state(&self) -> RecordState {
        let elapsed = self.elapsed_ms();
        RecordState {
            phase: if self.paused { "paused" } else { "recording" }.into(),
            elapsed_ms: elapsed.min(ff_core::capture::MAX_RECORD_MS),
            dropped_frames: 0,
            microphone_level: if self.ask.microphone && !self.muted { 0.4 } else { 0.0 },
            computer_level: if self.ask.computer_sound { 0.3 } else { 0.0 },
            bytes: elapsed.saturating_mul(48),
            free_bytes: 0,
            warnings: Vec::new(),
        }
    }

    fn pause(&mut self, on: bool) -> Result<()> {
        if on == self.paused {
            return Ok(());
        }
        if on {
            if let Some(at) = self.active_since.take() {
                self.accumulated = self.accumulated.saturating_add(at.elapsed());
            }
            self.paused = true;
        } else {
            self.active_since = Some(Instant::now());
            self.paused = false;
        }
        Ok(())
    }

    fn mute(&mut self, on: bool) -> Result<()> {
        self.muted = on;
        Ok(())
    }

    fn stop(self: Box<Self>) -> Result<Vec<TakePart>> {
        let duration_ms = self.elapsed_ms().max(100).min(ff_core::capture::MAX_RECORD_MS);
        write_moving_picture(&self.folder, self.ask.fps, duration_ms)?;
        let mut parts = vec![TakePart {
            kind: TakePartKind::Screen,
            file: "Screen recording.mp4".into(),
            start_ms: 0,
            duration_ms,
        }];
        if self.ask.microphone {
            write_tone(&self.folder, "microphone.wav", 880.0, duration_ms)?;
            parts.push(TakePart {
                kind: TakePartKind::Microphone,
                file: "microphone.wav".into(),
                start_ms: 0,
                duration_ms,
            });
        }
        if self.ask.computer_sound {
            write_tone(&self.folder, "computer.wav", 440.0, duration_ms)?;
            parts.push(TakePart {
                kind: TakePartKind::Computer,
                file: "computer.wav".into(),
                start_ms: 0,
                duration_ms,
            });
        }
        if self.ask.pointer != PointerMode::None {
            write_pointer_track(&self.folder, duration_ms, self.ask.clicks)?;
            parts.push(TakePart {
                kind: TakePartKind::Pointer,
                file: "pointer.json".into(),
                start_ms: 0,
                duration_ms,
            });
        }
        if self.ask.keys {
            write_keys(&self.folder, duration_ms)?;
            parts.push(TakePart {
                kind: TakePartKind::Keys,
                file: "keys.json".into(),
                start_ms: 0,
                duration_ms,
            });
        }
        Ok(parts)
    }

    fn cancel(self: Box<Self>) {}
}
