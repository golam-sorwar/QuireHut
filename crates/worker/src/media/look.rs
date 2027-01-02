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
        MediaAsk::Levels => levels(&source),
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

/// Sample peaks in 50 ms blocks, and RMS across all channels of the first
/// track. Unlike the overview, this preserves opposing stereo peaks. Only
/// short listening samples need these measurements, never the full source.
fn levels(source: &Source) -> Result<Value> {
    let bad = || FfError::damaged("the sample levels could not be measured");
    let track = source.tracks.iter().find(|t| t.kind == Kind::Audio).ok_or_else(bad)?;
    if !(1..=8).contains(&track.channels) || !(1..=192000).contains(&track.rate) {
        return Err(FfError::unsupported(
            "the sample rate or channel count cannot be metered",
        ));
    }
    let per_second = (track.rate * track.channels) as usize;
    let mut cmd = engine("ffmpeg")?;
    cmd.args(["-nostdin", "-xerror"]);
    local_input(&mut cmd, &source.path)?;
    cmd.args(["-map", "0:a:0", "-t", "5", "-c:a", "pcm_s16le", "-f", "s16le", "pipe:1"]);
    let mut child = cmd.stdout(Stdio::piped()).spawn()?;
    let result = measure(child.stdout.take().ok_or(FfError::WorkerCrashed)?, per_second);
    // Drop the pipe before waiting, including on malformed or oversized output.
    if !child.wait()?.success() {
        return Err(bad());
    }
    result
}

fn measure(mut from: impl Read, per_second: usize) -> Result<Value> {
    let bad = || FfError::damaged("the sample levels could not be measured");
    let mut blocks = [0u16; 100];
    let mut energy = 0u64;
    let mut count = 0usize;
    let (mut buffer, mut odd) = (vec![0u8; 64 << 10], 0);
    loop {
        let n = from.read(&mut buffer[odd..])?;
        if n == 0 {
            break;
        }
        let full = odd + n;
        for pair in buffer[..full].as_chunks::<2>().0 {
            if count >= per_second * 5 {
                return Err(bad());
            }
            let v = i16::from_le_bytes(*pair).unsigned_abs();
            let block = &mut blocks[count * 20 / per_second];
            *block = (*block).max(v);
            energy += u64::from(v).pow(2);
            count += 1;
        }
        odd = full % 2;
        buffer[0] = buffer[full - 1];
    }
    if count == 0 || odd != 0 {
        return Err(bad());
    }
    let peaks: Vec<f64> = blocks[..(count * 20).div_ceil(per_second)]
        .iter()
        .map(|&v| f64::from(v) / 32768.)
        .collect();
    Ok(json!({
        "blocks": peaks,
        "rms": (energy as f64 / count as f64).sqrt() / 32768.,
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
        let samples = buffer[..full].as_chunks::<2>().0;
        add_peaks(&mut peaks, each, at, samples);
        at += samples.len() as u64;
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

/// Reduce whole stretches at a time so long recordings need just a few divisions per
/// column. Use the same division at the edges as for individual samples: rounding
/// a fractional bucket width can otherwise move a transient into the next column.
fn add_peaks(peaks: &mut [u16], each: f64, mut at: u64, mut samples: &[[u8; 2]]) {
    let last = peaks.len() - 1;
    let index = |n: u64| ((n as f64 / each) as usize).min(last);
    while !samples.is_empty() {
        let column = index(at);
        let mut count = samples.len();
        if index(at + count as u64 - 1) != column {
            let end = ((column + 1) as f64 * each).ceil() as u64;
            count = end.saturating_sub(at).clamp(1, count as u64) as usize;
            while count > 1 && index(at + count as u64 - 1) != column {
                count -= 1;
            }
            while count < samples.len() && index(at + count as u64) == column {
                count += 1;
            }
        }
        let (block, rest) = samples.split_at(count);
        peaks[column] = block
            .iter()
            .fold(peaks[column], |peak, &v| peak.max(i16::from_le_bytes(v).unsigned_abs()));
        at += count as u64;
        samples = rest;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waveform_columns_match_per_sample_peaks_across_reads() {
        let mut samples: Vec<_> = (0..40027_u32)
            .map(|i| (i.wrapping_mul(7919) as i16).to_le_bytes())
            .collect();
        samples[32767] = i16::MIN.to_le_bytes();
        for each in [1., 1.01, 10.001, 15.4, 8007. / 13., 32768., 1e9] {
            let mut reference = vec![0; 4000];
            let mut peaks = vec![0; 4000];
            for (i, &v) in samples.iter().enumerate() {
                let col = ((i as f64 / each) as usize).min(3999);
                reference[col] = reference[col].max(i16::from_le_bytes(v).unsigned_abs());
            }
            for (i, chunk) in samples.chunks(109).enumerate() {
                add_peaks(&mut peaks, each, (i * 109) as u64, chunk);
            }
            assert_eq!(peaks, reference);
        }
    }

    #[test]
    fn sample_levels_preserve_stereo_peaks_and_reject_truncated_or_oversized_audio() {
        let pcm: Vec<u8> = [i16::MIN, i16::MAX, 0, 0]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect();
        let levels = measure(pcm.as_slice(), 40).unwrap();
        assert_eq!(levels["blocks"], json!([1., 0.]));
        assert!((levels["rms"].as_f64().unwrap() - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.0001);
        assert!(measure(&pcm[..7], 40).is_err());
        assert!(measure(&pcm[..0], 40).is_err());
        assert!(measure(&[0u8; 402][..], 40).is_err());
    }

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
