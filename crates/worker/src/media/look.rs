//! What the page asks about a file before anything is made.
pub use super::source::probe;
use super::{
    cut, engine, local_input, mend, overhead, picture_encoder, readable,
    settings::{container, parse, title, Settings},
    source::Source,
    streams::{self, Deal, Kind},
};
use ff_core::{protocol::Input, FfError, MediaAsk, Result};
use serde_json::{json, Value};
use std::{io::Read, process::Stdio};

pub fn answer(input: &Input, ask: &MediaAsk) -> Result<Value> {
    let source = Source::read(&input.path)?;
    match ask {
        MediaAsk::Plan { format, settings } => plan(&source, format, settings),
        MediaAsk::Film { count, start, end } => {
            if source.width == 0 || !readable(source.codec()) {
                return Ok(json!([]));
            }
            let end = if end.is_finite() && *end > 0. {
                end.min(source.duration)
            } else {
                source.duration
            };
            let start = if start.is_finite() { start.clamp(0., end) } else { 0. };
            Ok(json!(mend::film(&source, *count, start, end)?))
        }
        MediaAsk::Wave { points } => Ok(json!(wave(&source, (*points).clamp(16, 4000) as usize)?)),
    }
}

/// Every track with what will happen to it, and whether that is possible at all.
fn plan(source: &Source, format: &str, settings: &Value) -> Result<Value> {
    let mut s = parse(settings)?;
    let target = container(format)?;
    if s.task == "repair" {
        // Copying is tried first, and what it can't save is converted.
        let copy = Settings {
            codec: "copy".into(),
            ..s.clone()
        };
        if super::check(source, &copy, &target, &streams::choices(source, &copy, &target)).is_ok() {
            s = copy;
        }
    }
    streams::prefer_copy(source, &mut s, &target);
    let list = streams::choices(source, &s, &target);
    let kept = cut::Kept::new(&s, source.duration);
    let seconds = kept.as_ref().map_or(0., |k| k.seconds()) / s.speed.unwrap_or(1.);
    let problem = super::check(source, &s, &target, &list)
        .and(kept.map(drop))
        .err()
        .map(|e| match e {
            FfError::InvalidRequest { detail } => detail,
            _ => "this combination isn’t possible".into(),
        });
    let codec = streams::picture_codec(source, &s, &target);
    let film = !target.video.is_empty();
    let copy_picture = film && !s.copies() && list.iter().any(|c| c.track.kind == Kind::Video && c.deal == Deal::Copy);
    let encoder = if film && !s.copies() && !copy_picture {
        picture_encoder(&s, codec, &target)
    } else {
        None
    };
    // Lists of codecs promise more than a computer has, so the engine is asked.
    let problem = problem.or_else(|| {
        (film && !s.copies() && !copy_picture && encoder.is_none())
            .then(|| format!("this computer can’t write {} video", title(codec)))
    });
    let sounds = list
        .iter()
        .filter(|c| c.track.kind == Kind::Audio && c.deal != Deal::Lose)
        .count();
    Ok(json!({
        "tracks": streams::describe(&list),
        "problem": problem,
        "seconds": seconds,
        "chapters": if s.strip_metadata || matches!(target.mux, "gif" | "avi" | "flv" | "mpegts" | "mpeg") { 0 } else { source.chapters.len() },
        "hdr": source.hdr,
        "variable": source.variable,
        "encoder": encoder,
        "overhead": s.max_bytes.map(|m| overhead(target.mux, m, seconds, source.fps, sounds as u64)),
        "hevc": { "read": readable("hevc"), "write": picture_encoder(&s, "hevc", &target).is_some() },
        "name": title(source.codec()),
    }))
}

/// The loudest moment in each of `points` equal stretches, from 0 to 100.
fn wave(source: &Source, points: usize) -> Result<Vec<u8>> {
    const RATE: f64 = 8000.;
    if source.count(Kind::Audio) == 0 || source.duration <= 0. {
        return Ok(vec![]);
    }
    let mut cmd = engine("ffmpeg")?;
    cmd.args(["-nostdin", "-xerror"]);
    local_input(&mut cmd, &source.path)?;
    cmd.args([
        "-map",
        "0:a:0",
        "-af",
        "aresample=async=1:first_pts=0",
        "-ac",
        "1",
        "-ar",
        "8000",
    ]);
    cmd.args(["-c:a", "pcm_s16le", "-f", "s16le", "pipe:1"]);
    let mut child = cmd.stdout(Stdio::piped()).spawn()?;
    let mut from = child.stdout.take().ok_or(FfError::WorkerCrashed)?;
    let mut peaks = vec![0u16; points];
    let each = (source.duration * RATE / points as f64).max(1.);
    let (mut buffer, mut at, mut odd) = (vec![0u8; 64 << 10], 0u64, 0);
    loop {
        let n = from.read(&mut buffer[odd..])?;
        if n == 0 {
            break;
        }
        let full = odd + n;
        for pair in buffer[..full].as_chunks::<2>().0 {
            let i = ((at as f64 / each) as usize).min(points - 1);
            peaks[i] = peaks[i].max(i16::from_le_bytes(*pair).unsigned_abs());
            at += 1;
        }
        odd = full % 2;
        buffer[0] = buffer[full - 1];
    }
    if !child.wait()?.success() || at == 0 || odd != 0 {
        return Err(FfError::damaged("the audio could not be read for the waveform"));
    }
    Ok(peaks
        .into_iter()
        .map(|p| (p as f64 / 32768. * 100.).ceil().min(100.) as u8)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn film_strip_clamps_inverted_and_non_finite_ranges() {
        if !super::super::available() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        // Raw frames and the built-in MPEG-4 encoder, which the bundled engine always has. It has no
        // lavfi input and no libx264.
        let (w, h) = (64usize, 64usize);
        let mut frames = Vec::new();
        for t in 0..10usize {
            for i in 0..w * h {
                let (x, y) = (i % w, i / w);
                frames.extend([(x * 4 + t * 8) as u8, (y * 4) as u8, (t * 24) as u8]);
            }
        }
        let raw = tmp.path().join("frames.raw");
        std::fs::write(&raw, frames).unwrap();
        let file = tmp.path().join("clip.mp4");
        let mut cmd = engine("ffmpeg").unwrap();
        cmd.stderr(Stdio::piped())
            .args([
                "-f",
                "rawvideo",
                "-pixel_format",
                "rgb24",
                "-video_size",
                "64x64",
                "-framerate",
                "10",
                "-i",
            ])
            .arg(&raw)
            .args(["-c:v", "mpeg4", "-q:v", "2", "-pix_fmt", "yuv420p", "-y"])
            .arg(&file);
        let made = cmd.output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        let input = Input {
            path: file,
            ..Default::default()
        };
        for (start, end) in [(f64::INFINITY, 1.0), (10.0, 0.5), (f64::NAN, f64::INFINITY)] {
            let frames = answer(&input, &MediaAsk::Film { count: 2, start, end }).unwrap();
            let list = frames.as_array().unwrap();
            assert_eq!(list.len(), 2);
            assert!(
                list.iter()
                    .all(|v| v.as_str().is_some_and(|s| s.starts_with("data:image/jpeg;base64,"))),
                "expected valid frames for start={start}, end={end}, got {list:?}"
            );
        }
    }
}
