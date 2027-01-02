//! A film made of clips, titles, pictures and sound.
use super::{
    draw, execute, ffmpeg, local_input,
    settings::{container, Settings},
    source::{Kind, Source},
    Progress,
};
use ff_core::{
    film,
    protocol::{Produced, Work},
    Adjust, FfError, OutputFacts, Result,
};
use image::{imageops, RgbaImage};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn is_default(a: &Adjust) -> bool {
    a == &Adjust::default()
}

/// Colour and light filters for one clip, using named ffmpeg filters.
pub fn color_filters(a: &Adjust, _out: &Path, _name: &str) -> Result<Vec<String>> {
    if is_default(a) {
        return Ok(vec![]);
    }
    let mut steps = Vec::new();

    // Exposure as gain, brightness as offset, contrast and gamma via eq.
    let gain = 2f64.powf(a.exposure as f64);
    let bright = (a.brightness / 200.0) as f64;
    let contrast = if a.contrast >= 0.0 {
        1.0 + (a.contrast as f64 / 50.0)
    } else {
        1.0 + (a.contrast as f64 / 100.0)
    };
    let gamma = a.gamma.unwrap_or(1.0) as f64;
    let sat = (1.0 + a.saturation as f64 / 100.0) * (1.0 + a.vibrance as f64 / 200.0);
    if (gain - 1.0).abs() > 0.001
        || bright.abs() > 0.001
        || (contrast - 1.0).abs() > 0.001
        || (gamma - 1.0).abs() > 0.001
        || (sat - 1.0).abs() > 0.001
    {
        // eq applies: out = (in * contrast + brightness) ; gamma and saturation separate
        let b = bright + (gain - 1.0) * 0.5;
        let c = (contrast * gain).clamp(0.0, 10.0);
        steps.push(format!(
            "eq=contrast={c:.4}:brightness={b:.4}:saturation={sat:.4}:gamma={gamma:.4}"
        ));
    }

    // Warmth and tint via colorchannelmixer (rgb).
    let temp = a.temperature as f64 / 100.0;
    let tint = a.tint as f64 / 100.0;
    if temp.abs() > 0.001 || tint.abs() > 0.001 {
        let rr = (1.0 + temp * 0.25).clamp(0.0, 2.0);
        let bb = (1.0 - temp * 0.25).clamp(0.0, 2.0);
        let gg = (1.0 - tint * 0.20).clamp(0.0, 2.0);
        steps.push(format!("colorchannelmixer=rr={rr:.3}:gg={gg:.3}:bb={bb:.3}"));
    }

    // Grayscale.
    if a.grayscale {
        steps.push("hue=s=0".to_string());
    }

    // Fade (lift blacks).
    if a.fade > 0.0 {
        let f = ((a.fade as f64 / 100.0) * 0.35).clamp(0.0, 0.9);
        // lift black level via lutyuv/rgb
        let yoff = (f * 255.0).round() as i32;
        let yscale = ((1.0 - f) * 255.0).round() as i32;
        steps.push(format!("lutyuv=y='({yscale}*val+{yoff}*255)/255'"));
    }

    // Vignette.
    if a.vignette != 0.0 {
        let angle = (std::f64::consts::FRAC_PI_2 * (1.0 - (a.vignette as f64 / 100.0) * 0.6))
            .clamp(0.2, std::f64::consts::FRAC_PI_2);
        steps.push(format!("vignette=angle={angle:.4}"));
    }

    if a.clarity != 0.0 {
        let amount = (a.clarity as f64 / 100.0) * 0.8;
        steps.push(format!("unsharp=5:5:{amount:.3}:5:5:0.0"));
    }
    if a.blur > 0.0 {
        let sigma = (a.blur as f64 / 10.0).max(0.3);
        steps.push(format!("gblur=sigma={sigma:.3}"));
    }
    if a.sharpen > 0.0 {
        let amount = (a.sharpen as f64 / 100.0) * 1.5;
        steps.push(format!("unsharp=5:5:{amount:.3}:5:5:0.0"));
    }
    Ok(steps)
}

fn even(v: f64) -> u32 {
    ((v.round() as i64).max(2) / 2 * 2) as u32
}

fn place_xy(place: film::Place, fw: u32, fh: u32, ow: u32, oh: u32) -> (i64, i64) {
    let (fw, fh, ow, oh) = (fw as i64, fh as i64, ow as i64, oh as i64);
    match place {
        film::Place::Top => ((fw - ow) / 2, 0),
        film::Place::Center => ((fw - ow) / 2, (fh - oh) / 2),
        film::Place::Bottom => ((fw - ow) / 2, fh - oh),
        film::Place::TopLeft => (0, 0),
        film::Place::TopRight => (fw - ow, 0),
        film::Place::BottomLeft => (0, fh - oh),
        film::Place::BottomRight => (fw - ow, fh - oh),
    }
}

fn crop_offset(pos: film::CropPosition, axis: char) -> &'static str {
    match (pos, axis) {
        (film::CropPosition::Top, 'y') | (film::CropPosition::Left, 'x') => "0",
        (film::CropPosition::Bottom, 'y') | (film::CropPosition::Right, 'x') => "(in_h-out_h)",
        _ if axis == 'x' => "(in_w-out_w)/2",
        _ => "(in_h-out_h)/2",
    }
}
fn crop_offset_pair(pos: film::CropPosition) -> (&'static str, &'static str) {
    (crop_offset(pos, 'x'), crop_offset(pos, 'y'))
}

fn title_png(title: &film::Title, w: u32, h: u32, out: &Path, name: &str) -> Result<(PathBuf, u32, u32)> {
    let s = Settings {
        text: title.text.clone(),
        text_colour: if title.colour.is_empty() {
            "#ffffff".into()
        } else {
            title.colour.clone()
        },
        size: Some((title.size / h as f32).clamp(0.02, 0.25)),
        opacity: Some(1.0),
        position: match title.kind {
            film::TitleKind::Lower => "bottom-left".into(),
            film::TitleKind::Big => "centre".into(),
            _ => match title.place {
                film::Place::Top => "centre".into(), // we'll position via overlay
                _ => "centre".into(),
            },
        },
        ..Default::default()
    };
    // Draw the text the existing way, then place it on a transparent frame-sized canvas.
    let rendered = draw::mark(&s, None, w, h)?;
    let rgba = rendered.to_rgba8();
    // Find ink bounds to position according to place/kind.
    let ink = rgba.enumerate_pixels().filter(|(_, _, p)| p[3] > 0);
    let bounds = ink.fold((w, h, 0u32, 0u32), |b, (x, y, _)| {
        (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y))
    });
    let mut sheet = RgbaImage::new(w, h);
    if bounds.0 <= bounds.2 {
        let (tw, th) = (bounds.2 - bounds.0 + 1, bounds.3 - bounds.1 + 1);
        let gap = (w.min(h) as f32 * 0.06) as i64;
        let (fw, fh) = (w as i64 - tw as i64, h as i64 - th as i64);
        let (x, y) = match title.kind {
            film::TitleKind::Lower => (gap, fh - gap),
            film::TitleKind::Big => (fw / 2, fh / 2),
            film::TitleKind::Plain | film::TitleKind::Motion => match title.place {
                film::Place::Top => (fw / 2, gap),
                film::Place::Center => (fw / 2, fh / 2),
                film::Place::Bottom => (fw / 2, fh - gap),
                film::Place::TopLeft => (gap, gap),
                film::Place::TopRight => (fw - gap, gap),
                film::Place::BottomLeft => (gap, fh - gap),
                film::Place::BottomRight => (fw - gap, fh - gap),
            },
        };
        let cropped = imageops::crop_imm(&rgba, bounds.0, bounds.1, tw, th).to_image();
        // Optional background box for lower third / plain readability.
        if let Some(bg) = &title.background {
            if let Ok(c) = ff_imaging::geometry::colour(bg) {
                let pad = (th as f32 * 0.25) as i64;
                let (bx, by, bw, bh) = (
                    (x - pad).max(0),
                    (y - pad).max(0),
                    tw as i64 + pad * 2,
                    th as i64 + pad * 2,
                );
                let overlay = RgbaImage::from_pixel(bw as u32, bh as u32, image::Rgba([c[0], c[1], c[2], 180]));
                imageops::overlay(&mut sheet, &overlay, bx, by);
            }
        }
        imageops::overlay(&mut sheet, &cropped, x, y);
    } else {
        // no ink (empty text) - keep transparent
        imageops::overlay(&mut sheet, &rgba, 0, 0);
    }
    let file = out.join(format!("{name}.png"));
    fs::write(&file, draw::png(&image::DynamicImage::ImageRgba8(sheet))?)?;
    Ok((file, w, h))
}

fn clip_time(clip: &film::Clip, source_dur: f64) -> (f64, f64) {
    let from = (clip.from as f64 / 1000.0).max(0.0);
    let mut to = if clip.to == 0 {
        source_dur
    } else {
        clip.to as f64 / 1000.0
    };
    if source_dur > 0.0 {
        to = to.min(source_dur);
    }
    if to <= from {
        to = if source_dur > from { source_dur } else { from + 0.04 };
    }
    (from, to)
}

fn title_time(t: &film::Title, total: f64) -> (f64, f64) {
    let from = (t.from as f64 / 1000.0).clamp(0.0, total.max(0.0));
    let to = if t.to == 0 {
        total
    } else {
        (t.to as f64 / 1000.0).clamp(0.0, total.max(from))
    };
    (from, to.max(from))
}

fn overlay_time(o: &film::Overlay, total: f64) -> (f64, f64) {
    let from = (o.from as f64 / 1000.0).clamp(0.0, total.max(0.0));
    let to = if o.to == 0 {
        total
    } else {
        (o.to as f64 / 1000.0).clamp(0.0, total.max(from))
    };
    (from, to.max(from))
}

fn is_image_input(path: &Path, source: Option<&Source>) -> bool {
    if let Some(s) = source {
        if s.count(Kind::Video) > 0 && s.duration > 0.0 {
            return false;
        }
    }
    image::image_dimensions(path).is_ok()
}

fn total_duration(work: &Work, film: &film::Film, sources: &[Option<Source>]) -> f64 {
    let mut total = 0.0f64;
    for (i, c) in film.clips.iter().enumerate() {
        let src = sources[i].as_ref();
        let input = &work.inputs[c.input as usize];
        let is_img = is_image_input(&input.path, src);
        let dur = if is_img {
            let ms = if c.to == 0 {
                3000u64.max(c.from.saturating_add(3000))
            } else {
                c.to.saturating_sub(c.from)
            };
            (ms as f64 / 1000.0).max(0.04)
        } else {
            let src_dur = src.map(|s| s.duration).unwrap_or(0.0);
            let (from, to) = clip_time(c, src_dur);
            ((to - from) / (c.speed.max(0.1) as f64)).max(0.04)
        };
        // Basic transition overlap is not applied yet; keep full duration.
        total += dur;
    }
    total.max(0.04)
}

fn has_sidechaincompress() -> bool {
    // The bundled quirehut-ffmpeg does not include sidechaincompress.
    // Prefer the real filter when available.
    let Ok(mut cmd) = super::engine("ffmpeg") else {
        return false;
    };
    let out = cmd
        .args(["-hide_banner", "-filters"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout).contains("sidechaincompress"),
        Err(_) => false,
    }
}

fn loud_windows_in_file(path: &Path, from: f64, dur: f64, speed: f64) -> Result<Vec<(f64, f64)>> {
    let mut cmd = super::engine("ffmpeg")?;
    if from > 0.0 {
        cmd.arg("-ss").arg(format!("{from:.3}"));
    }
    cmd.arg("-t").arg(format!("{dur:.3}"));
    super::local_input(&mut cmd, path)?;
    let mut af = String::new();
    if (speed - 1.0).abs() > 0.001 {
        let mut sp = speed.clamp(0.25, 4.0);
        while sp > 2.0 {
            af.push_str("atempo=2.0,");
            sp /= 2.0;
        }
        while sp < 0.5 {
            af.push_str("atempo=0.5,");
            sp /= 0.5;
        }
        af.push_str(&format!("atempo={sp:.4},"));
    }
    af.push_str("aresample=8000,aformat=sample_fmts=s16:channel_layouts=mono");
    cmd.args(["-vn", "-af", &af, "-f", "s16le", "-"]);
    let out = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()?;
    if !out.status.success() && out.stdout.is_empty() {
        return Err(FfError::damaged("could not read audio"));
    }
    let samples: Vec<i16> = out
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect();
    if samples.is_empty() {
        return Ok(vec![]);
    }
    let rate = 8000usize;
    let win = (rate / 10).max(1); // 100ms
    let mut rms: Vec<f64> = Vec::new();
    for chunk in samples.chunks(win) {
        let sum: f64 = chunk
            .iter()
            .map(|v| {
                let f = *v as f64;
                f * f
            })
            .sum();
        rms.push((sum / chunk.len() as f64).sqrt());
    }
    let max = rms.iter().cloned().fold(0.0f64, f64::max);
    if max <= 0.0 {
        return Ok(vec![]);
    }
    let threshold = max * 0.2;
    let mut ranges: Vec<(f64, f64)> = Vec::new();
    let mut start: Option<usize> = None;
    for (i, v) in rms.iter().enumerate() {
        let loud = *v >= threshold;
        match (start, loud) {
            (None, true) => start = Some(i),
            (Some(s), false) => {
                ranges.push((s as f64 * 0.1, i as f64 * 0.1));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        ranges.push((s as f64 * 0.1, rms.len() as f64 * 0.1));
    }
    Ok(ranges)
}

fn speech_ranges(work: &Work, film: &film::Film, sources: &[Option<Source>], total: f64) -> Vec<(f64, f64)> {
    let mut ranges: Vec<(f64, f64)> = Vec::new();
    let mut timeline = 0.0f64;
    for (i, c) in film.clips.iter().enumerate() {
        let src = sources[i].as_ref();
        let input_path = &work.inputs[c.input as usize].path;
        let is_img = is_image_input(input_path, src);
        let src_dur = src.map(|s| s.duration).unwrap_or(0.0);
        let (from, to) = if is_img {
            (
                0.0,
                (if c.to == 0 {
                    3000u64.max(c.from.saturating_add(3000))
                } else {
                    c.to.saturating_sub(c.from)
                } as f64
                    / 1000.0)
                    .max(0.04),
            )
        } else {
            clip_time(c, src_dur)
        };
        let dur = ((to - from) / (c.speed.max(0.1) as f64)).max(0.04);
        let has_audio = !is_img && src.map(|s| s.count(Kind::Audio) > 0).unwrap_or(false) && !c.muted && c.volume > 0.0;
        if has_audio {
            if let Ok(windows) = loud_windows_in_file(input_path, from, to - from, c.speed as f64) {
                for (s, e) in windows {
                    let a = (timeline + s).clamp(0.0, total);
                    let b = (timeline + e).clamp(0.0, total);
                    if b > a + 0.05 {
                        ranges.push((a, b));
                    }
                }
            } else {
                ranges.push((timeline, (timeline + dur).min(total)));
            }
        }
        timeline += dur;
    }
    ranges.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (a, b) in ranges {
        if let Some(last) = merged.last_mut() {
            if a <= last.1 + 0.05 {
                last.1 = last.1.max(b);
                continue;
            }
        }
        merged.push((a, b));
    }
    merged
}

fn picture_reaches_end(path: &Path, total: f64, slack: f64) -> Result<bool> {
    if let Some(duration) = super::system::video_duration(path)? {
        return Ok((duration - total).abs() <= slack);
    }
    // WebM may give a duration only for the container. Seek near the end and
    // bound the number of packets even if the nearest key frame is far away.
    let mut cmd = super::engine("ffprobe")?;
    let start = (total - slack).max(0.);
    cmd.args([
        "-select_streams",
        "V:0",
        "-show_entries",
        "packet=pts_time",
        "-of",
        "csv=p=0",
    ]);
    cmd.arg("-read_intervals").arg(format!("{start:.6}%+#8192"));
    local_input(&mut cmd, path)?;
    let output = cmd.output()?;
    Ok(output.status.success()
        && String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.split(',').next()?.parse::<f64>().ok())
            .any(|t| (total - t).abs() <= slack))
}

pub fn make(
    work: &Work,
    film: &film::Film,
    format: &str,
    quality: Option<u8>,
    max_bytes: Option<u64>,
    progress: &Progress<'_>,
) -> Result<Vec<Produced>> {
    if film.clips.is_empty() {
        return Err(FfError::invalid("add at least one clip"));
    }
    if film.clips.len() > film::MAX_CLIPS {
        return Err(FfError::invalid("too many clips"));
    }
    if film.titles.len() > film::MAX_TITLES || film.overlays.len() > film::MAX_OVERLAYS {
        return Err(FfError::invalid("too many titles or pictures"));
    }
    if film.sounds.len() > film::MAX_SOUNDS || film.subtitles.len() > film::MAX_TITLES {
        return Err(FfError::invalid("too many sounds or subtitles"));
    }
    let width = even(film.width.clamp(2, film::MAX_SIDE) as f64);
    let height = even(film.height.clamp(2, film::MAX_SIDE) as f64);
    let fps = (film.fps as f64).clamp(1.0, 120.0);
    let target = container(format)?;
    let out = work.out.join("000000");

    // Validate titles early.
    for t in &film.titles {
        if t.text.trim().is_empty() {
            continue;
        }
        if t.text.chars().any(|c| {
            let u = c as u32;
            (0x1F300..=0x1FAFF).contains(&u)
                || (0x2600..=0x27BF).contains(&u)
                || (0xFE00..=0xFE0F).contains(&u)
                || (0x1F1E6..=0x1F1FF).contains(&u)
                || u == 0x200D
        }) {
            return Err(FfError::invalid("emoji are not supported in titles"));
        }
    }

    let mut sources: Vec<Option<Source>> = Vec::new();
    for c in &film.clips {
        let input = work
            .inputs
            .get(c.input as usize)
            .ok_or_else(|| FfError::invalid("a clip points to a missing file"))?;
        sources.push(Source::read(&input.path).ok());
    }
    let mut playable = film.clone();
    let has_transition = film.clips.iter().any(|c| c.into.kind != film::TransitionKind::None);
    // Older projects can apply a transition to every clip. The first has no predecessor.
    playable.clips[0].into = film::Transition::default();
    for (clip, source) in playable.clips.iter_mut().zip(&sources) {
        if clip.to == 0 {
            clip.to = match source {
                Some(s) if s.duration > 0. => (s.duration * 1000.).round() as u64,
                _ if is_image_input(&work.inputs[clip.input as usize].path, source.as_ref()) => {
                    clip.from.saturating_add(3000)
                }
                _ => return Err(FfError::invalid("set an end time for the clip")),
            };
            if clip.to <= clip.from {
                return Err(FfError::invalid("the clip starts after the end of the video"));
            }
        }
    }
    playable.check()?;
    let film = &playable;
    let total = total_duration(work, film, &sources);

    progress("preparing", 0, Some(film.clips.len() as u32));
    let mut cmd = ffmpeg()?;
    cmd.args(["-nostdin"]);

    // Clip inputs
    for (i, c) in film.clips.iter().enumerate() {
        let input = &work.inputs[c.input as usize];
        let src = sources[i].as_ref();
        let is_img = is_image_input(&input.path, src);
        if is_img {
            let ms = if c.to == 0 {
                3000u64.max(c.from.saturating_add(3000))
            } else {
                c.to.saturating_sub(c.from)
            };
            let dur = (ms as f64 / 1000.0).max(0.04);
            cmd.args(["-loop", "1", "-t", &format!("{dur:.3}")]);
            local_input(&mut cmd, &input.path)?;
        } else {
            let src_dur = src.map(|s| s.duration).unwrap_or(0.0);
            let (from, to) = clip_time(c, src_dur);
            if from > 0.0 {
                cmd.arg("-ss").arg(format!("{from:.3}"));
            }
            if to > from {
                cmd.arg("-t").arg(format!("{:.3}", to - from));
            }
            local_input(&mut cmd, &input.path)?;
        }
    }

    // Title image inputs
    let mut title_files: Vec<(usize, f64, f64, film::TitleKind, film::Place)> = Vec::new();
    let mut title_tmps: Vec<std::path::PathBuf> = Vec::new();
    for (ti, t) in film.titles.iter().enumerate() {
        if t.text.trim().is_empty() {
            continue;
        }
        let (from, to) = title_time(t, total);
        if to - from < 0.01 {
            continue;
        }
        let (file, _, _) = title_png(t, width, height, &work.out, &format!("title{ti}"))?;
        let idx = film.clips.len() + title_files.len();
        cmd.args(["-loop", "1", "-t", &format!("{total:.3}")])
            .arg("-i")
            .arg(&file);
        title_tmps.push(file);
        title_files.push((idx, from, to, t.kind, t.place));
    }

    // Picture/logo overlay inputs
    let mut overlay_files: Vec<(usize, f64, f64, film::Place, f32, f32)> = Vec::new();
    for (oi, o) in film.overlays.iter().enumerate() {
        let input = work
            .inputs
            .get(o.input as usize)
            .ok_or_else(|| FfError::invalid("a picture points to a missing file"))?;
        let (from, to) = overlay_time(o, total);
        if to - from < 0.01 {
            continue;
        }
        let idx = film.clips.len() + title_files.len() + overlay_files.len();
        cmd.args(["-loop", "1", "-t", &format!("{total:.3}")])
            .arg("-i")
            .arg(&input.path);
        overlay_files.push((
            idx,
            from,
            to,
            o.place,
            o.width.clamp(1.0, 100.0),
            o.opacity.clamp(0.0, 1.0),
        ));
        let _ = oi;
    }

    // Sound inputs
    type SoundInput = (usize, u32, u64, u64, u64, f32, u64, u64, bool, bool, bool, f64, bool);
    let mut sound_inputs: Vec<SoundInput> = Vec::new();
    // (input_idx, _input, from, to, at, volume, fade_in, fade_out, duck, repeat, loud, src_dur, has_audio)
    for s in &film.sounds {
        let input = work
            .inputs
            .get(s.input as usize)
            .ok_or_else(|| FfError::invalid("a sound points to a missing file"))?;
        let src = Source::read(&input.path).ok();
        let src_dur = src.as_ref().map(|x| x.duration).unwrap_or(0.0);
        let has_audio = src.as_ref().map(|x| x.count(Kind::Audio) > 0).unwrap_or(false);
        let idx = film.clips.len() + title_files.len() + overlay_files.len() + sound_inputs.len();
        local_input(&mut cmd, &input.path)?;
        sound_inputs.push((
            idx, s.input, s.from, s.to, s.at, s.volume, s.fade_in, s.fade_out, s.duck, s.repeat, s.loud, src_dur,
            has_audio,
        ));
    }

    // Filter graph
    let mut graph = String::new();
    let mut vlabels: Vec<String> = Vec::new();
    let mut alabels: Vec<String> = Vec::new();

    for (i, c) in film.clips.iter().enumerate() {
        let src = sources[i].as_ref();
        let input_path = &work.inputs[c.input as usize].path;
        let is_img = is_image_input(input_path, src);
        let src_dur = src.map(|s| s.duration).unwrap_or(0.0);
        let (from, to) = if is_img {
            (
                0.0,
                (if c.to == 0 {
                    3000u64.max(c.from.saturating_add(3000))
                } else {
                    c.to.saturating_sub(c.from)
                } as f64
                    / 1000.0)
                    .max(0.04),
            )
        } else {
            clip_time(c, src_dur)
        };
        let dur = ((to - from) / (c.speed.max(0.1) as f64)).max(0.04);

        let mut vf: Vec<String> = Vec::new();
        let mut blur_chain = false;
        if is_img {
            vf.push(format!("scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1"));
        } else {
            vf.push("scale=trunc(iw*sar/2)*2:trunc(ih/2)*2,setsar=1".into());
            if c.deshake {
                vf.push("deshake".into());
            }
            let (cx, cy) = crop_offset_pair(c.crop_position);
            match c.fit {
                film::Fit::Fill => vf.push(format!("scale={width}:{height},setsar=1")),
                film::Fit::Cover => vf.push(format!(
                    "scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height}:{cx}:{cy},setsar=1"
                )),
                film::Fit::Contain => vf.push(format!(
                    "scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1"
                )),
                film::Fit::Blur => {
                    blur_chain = true;
                }
            }
            if c.turn == 90 {
                vf.push("transpose=clock".into());
            } else if c.turn == 180 {
                vf.push("hflip,vflip".into());
            } else if c.turn == 270 {
                vf.push("transpose=cclock".into());
            }
            if let Some(crop) = c.crop {
                let cw = crop.width.max(2).min(width);
                let ch = crop.height.max(2).min(height);
                let cx = crop.x.min(width.saturating_sub(2));
                let cy = crop.y.min(height.saturating_sub(2));
                vf.push(format!("crop={cw}:{ch}:{cx}:{cy},scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1"));
            }
            if (c.speed - 1.0).abs() > 0.001 {
                let speed = (c.speed as f64).clamp(0.25, 4.0);
                vf.push(format!("setpts=PTS/{speed:.4}"));
            } else {
                vf.push("setpts=PTS-STARTPTS".into());
            }
        }
        vf.push(format!("fps={fps:.3}"));
        vf.push(format!("trim=duration={dur:.3},setpts=PTS-STARTPTS"));
        // Per-clip light and colour.
        let color = color_filters(&c.look, &work.out, &format!("clip{i}"))?;
        vf.extend(color);
        vf.push("format=rgba".into());
        let vl = format!("v{i}");
        if blur_chain {
            // Blur fit: background is a cropped blurred fill, foreground is the whole picture.
            let base = vf.join(",");
            let bw = even((width as f64 / 8.0).max(2.0));
            let bh = even((height as f64 / 8.0).max(2.0));
            graph.push_str(&format!(
                "[{i}:v:0]{base},split[v{i}bg][v{i}fg];[v{i}bg]scale={bw}:{bh}:force_original_aspect_ratio=increase,crop={bw}:{bh},gblur=sigma=8,scale={width}:{height},setsar=1[v{i}b];[v{i}fg]scale={width}:{height}:force_original_aspect_ratio=decrease:force_divisible_by=2,setsar=1[v{i}f];[v{i}b][v{i}f]overlay=(W-w)/2:(H-h)/2[{vl}];"
            ));
        } else {
            graph.push_str(&format!("[{i}:v:0]{}[{vl}];", vf.join(",")));
        }
        vlabels.push(vl);

        let has_audio = !is_img && src.map(|s| s.count(Kind::Audio) > 0).unwrap_or(false) && !c.muted;
        let al = format!("a{i}");
        if has_audio {
            let mut af =
                vec!["aresample=48000:async=1:first_pts=0,aformat=sample_fmts=fltp:channel_layouts=stereo".to_string()];
            if (c.speed - 1.0).abs() > 0.001 {
                let mut speed = (c.speed as f64).clamp(0.25, 4.0);
                while speed > 2.0 {
                    af.push("atempo=2.0".into());
                    speed /= 2.0;
                }
                while speed < 0.5 {
                    af.push("atempo=0.5".into());
                    speed /= 0.5;
                }
                af.push(format!("atempo={speed:.4}"));
            }
            if (c.volume - 1.0).abs() > 0.001 {
                af.push(format!("volume={:.3}", c.volume));
            }
            af.push(format!("atrim=duration={dur:.3},asetpts=PTS-STARTPTS"));
            graph.push_str(&format!("[{i}:a:0]{}[{al}];", af.join(",")));
        } else {
            graph.push_str(&format!(
                "anullsrc=r=48000:cl=stereo,atrim=duration={dur:.3},asetpts=PTS-STARTPTS[{al}];"
            ));
        }
        alabels.push(al);
    }

    // Concatenate
    if vlabels.len() == 1 {
        graph.push_str(&format!("[{}]null[vbase];[{}]anull[voice];", vlabels[0], alabels[0]));
    } else {
        for (v, a) in vlabels.iter().zip(alabels.iter()) {
            graph.push_str(&format!("[{v}][{a}]"));
        }
        graph.push_str(&format!("concat=n={}:v=1:a=1[vbase][voice];", vlabels.len()));
    }

    // Sounds: place on the timeline, mix, duck under voice, loudnorm, limiter.
    let mut duck_labels: Vec<String> = Vec::new();
    let mut plain_labels: Vec<String> = Vec::new();
    let mut any_loud = film.loud;
    for (si, (idx, _input, s_from, s_to, s_at, volume, fade_in, fade_out, duck, repeat, loud, src_dur, has_audio)) in
        sound_inputs.iter().enumerate()
    {
        let src_dur = *src_dur;
        let from = (*s_from as f64 / 1000.0).max(0.0);
        let mut to = if *s_to == 0 {
            if src_dur > 0.0 {
                src_dur
            } else {
                total
            }
        } else {
            *s_to as f64 / 1000.0
        };
        if src_dur > 0.0 {
            to = to.min(src_dur);
        }
        if to <= from {
            continue;
        }
        let _seg = (to - from).max(0.04);
        let at = (*s_at as f64 / 1000.0).max(0.0);
        if at >= total {
            continue;
        }
        let need = (total - at).max(0.04);
        if !has_audio {
            continue;
        }
        let sl = format!("s{si}");
        let mut af: Vec<String> = Vec::new();
        af.push("aresample=48000:async=1:first_pts=0,aformat=sample_fmts=fltp:channel_layouts=stereo".to_string());
        af.push(format!("atrim=start={from:.3}:end={to:.3},asetpts=PTS-STARTPTS"));
        if *repeat {
            // Loop enough to cover the film.
            af.push("aloop=loop=-1:size=2147483647".to_string());
        }
        af.push(format!("atrim=duration={need:.3},asetpts=PTS-STARTPTS"));
        let vol = (*volume as f64).clamp(0.0, 10.0);
        if (vol - 1.0).abs() > 0.001 {
            af.push(format!("volume={vol:.3}"));
        }
        let fin = (*fade_in as f64 / 1000.0).max(0.0);
        if fin > 0.0 {
            af.push(format!("afade=t=in:st=0:d={fin:.3}"));
        }
        let fout = (*fade_out as f64 / 1000.0).max(0.0);
        if fout > 0.0 {
            let st = (need - fout).max(0.0);
            af.push(format!("afade=t=out:st={st:.3}:d={fout:.3}"));
        }
        if *loud {
            any_loud = true;
            af.push("loudnorm=I=-16:TP=-1.5:LRA=11".to_string());
        }
        let delay_ms = (at * 1000.0).round() as u64;
        if delay_ms > 0 {
            af.push(format!("adelay=delays={delay_ms}:all=1"));
        }
        // pad/trim to full film length so amix is predictable
        af.push(format!("apad,atrim=duration={total:.3},asetpts=PTS-STARTPTS"));
        graph.push_str(&format!("[{idx}:a:0]{}[{sl}];", af.join(",")));
        if *duck {
            duck_labels.push(sl);
        } else {
            plain_labels.push(sl);
        }
    }

    // Mix plain sounds with voice.
    let mut mix_base = "voice".to_string();
    if !plain_labels.is_empty() {
        let mut inputs = vec!["[voice]".to_string()];
        for l in &plain_labels {
            inputs.push(format!("[{l}]"));
        }
        let n = inputs.len();
        let out = "amixplain".to_string();
        graph.push_str(&format!(
            "{}amix=inputs={n}:duration=first:dropout_transition=0:normalize=0[{out}];",
            inputs.join("")
        ));
        mix_base = out;
    }

    // Duck selected sounds under the voice (sidechaincompress when available).
    let mut mixed = mix_base.clone();
    if !duck_labels.is_empty() {
        let duck_mix = if duck_labels.len() == 1 {
            duck_labels[0].clone()
        } else {
            let mut inputs = String::new();
            for l in &duck_labels {
                inputs.push_str(&format!("[{l}]"));
            }
            let out = "duckmix".to_string();
            graph.push_str(&format!(
                "{inputs}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0[{out}];",
                duck_labels.len()
            ));
            out
        };
        let ducked = "ducked".to_string();
        if has_sidechaincompress() {
            graph.push_str(&format!(
                "[{duck_mix}][voice]sidechaincompress=threshold=0.02:ratio=8:attack=20:release=250:makeup=1[{ducked}];"
            ));
        } else {
            let ranges = speech_ranges(work, film, &sources, total);
            if ranges.is_empty() {
                graph.push_str(&format!("[{duck_mix}]anull[{ducked}];"));
            } else {
                let cond = ranges
                    .iter()
                    .map(|(a, b)| format!("between(t\\,{a:.3}\\,{b:.3})"))
                    .collect::<Vec<_>>()
                    .join("+");
                graph.push_str(&format!("[{duck_mix}]volume=volume=0.25:enable='{cond}'[{ducked}];"));
            }
        }
        let out = "amixduck".to_string();
        graph.push_str(&format!(
            "[{mix_base}][{ducked}]amix=inputs=2:duration=first:dropout_transition=0:normalize=0[{out}];"
        ));
        mixed = out;
    }

    // Same loudness (when requested) and a limiter to avoid clipping.
    let mut final_audio = mixed;
    if any_loud {
        let out = "aloud".to_string();
        graph.push_str(&format!("[{final_audio}]loudnorm=I=-16:TP=-1.5:LRA=11[{out}];"));
        final_audio = out;
    }
    {
        let out = "aout".to_string();
        graph.push_str(&format!("[{final_audio}]alimiter=limit=0.95:level=0[{out}];"));
        final_audio = out;
        let _ = final_audio;
    }

    // Title overlays (transparent PNGs, timed with overlay+fade)
    let mut cur = "vbase".to_string();
    for (n, (idx, from, to, kind, _place)) in title_files.iter().enumerate() {
        let (from, to) = (*from, *to);
        let next = format!("vt{n}");
        let fade_d = ((to - from) * 0.15).clamp(0.08, 0.5).min((to - from) / 2.0);
        let (x, y) = match kind {
            film::TitleKind::Motion => {
                // Slide in from bottom and out.
                let y0 = height as f64;
                let slide = fade_d;
                let yexpr = format!(
                    "if(lt(t\\,{from:.3})\\,{y0:.0}\\,if(lt(t\\,{:.3})\\,{y0:.0}*({:.3}-t)/{slide:.3}\\,if(lt(t\\,{:.3})\\,0\\,{y0:.0}*(t-{:.3})/{slide:.3})))",
                    from + slide,
                    from + slide,
                    to - slide,
                    to - slide,
                );
                ("0".to_string(), yexpr)
            }
            _ => ("0".to_string(), "0".to_string()),
        };
        let enable = format!("between(t\\,{from:.3}\\,{to:.3})");
        // Fade alpha of the title input.
        graph.push_str(&format!(
            "[{idx}:v:0]format=rgba[t{n}];[{cur}][t{n}]overlay=x='{x}':y='{y}':enable='{enable}'[{next}];"
        ));
        cur = next;
    }

    // Picture/logo overlays
    for (n, (idx, from, to, place, w_pct, opacity)) in overlay_files.iter().enumerate() {
        let (from, to, w_pct, opacity) = (*from, *to, *w_pct, *opacity);
        let next = format!("vo{n}");
        let ow = ((width as f32) * (w_pct / 100.0)).round().max(2.0) as u32;
        let (x, y) = place_xy(*place, width, height, ow, ow); // approximate; overlay will use overlay_w/h
        let (xexpr, yexpr): (String, String) = match place {
            film::Place::Top => ("(W-w)/2".to_string(), "0".to_string()),
            film::Place::Center => ("(W-w)/2".to_string(), "(H-h)/2".to_string()),
            film::Place::Bottom => ("(W-w)/2".to_string(), "H-h".to_string()),
            film::Place::TopLeft => ("0".to_string(), "0".to_string()),
            film::Place::TopRight => ("W-w".to_string(), "0".to_string()),
            film::Place::BottomLeft => ("0".to_string(), "H-h".to_string()),
            film::Place::BottomRight => ("W-w".to_string(), "H-h".to_string()),
        };
        let alpha = if (opacity - 1.0).abs() > 0.01 {
            format!(",colorchannelmixer=aa={opacity:.3}")
        } else {
            String::new()
        };
        let enable = format!("between(t\\,{from:.3}\\,{to:.3})");
        graph.push_str(&format!(
            "[{idx}:v:0]scale={ow}:-1,format=rgba{alpha}[p{n}];[{cur}][p{n}]overlay=x={xexpr}:y={yexpr}:enable='{enable}'[{next}];"
        ));
        cur = next;
        let _ = (x, y);
    }

    // Final format
    let vout = "vfinal";
    graph.push_str(&format!("[{cur}]format=yuv420p[{vout}]"));

    cmd.arg("-filter_complex").arg(&graph);
    let is_gif = target.ext == "gif";
    cmd.args(["-map", &format!("[{vout}]")]);
    if !is_gif {
        cmd.args(["-map", "[aout]"]);
    }

    let audio_kbps: u64 = if is_gif { 0 } else { 128 };
    // Quality: 1=small, 2=balanced, 3=best (default balanced).
    let q = quality.unwrap_or(2).clamp(1, 3);
    let (crf_x264, crf_vp9, vt_bitrate) = match q {
        1 => (28, 36, "1500k"),
        3 => (20, 28, "5000k"),
        _ => (23, 32, "3000k"),
    };
    let mut video_kbps: Option<u64> = None;
    if let Some(limit) = max_bytes {
        let total_kbps = (limit as f64 * 8.0 / total.max(0.1) / 1000.0).max(64.0);
        let vk = (total_kbps - audio_kbps as f64 - 16.0).max(64.0) as u64;
        video_kbps = Some(vk);
    }

    if is_gif {
        // GIF: simple palette-less gif via ffmpeg gif muxer (already handled by filter chain).
        cmd.args(["-c:v", "gif"]);
    } else {
        let vcodec = if target.mux == "webm" {
            "libvpx-vp9"
        } else if cfg!(target_os = "macos") {
            "h264_videotoolbox"
        } else {
            "libx264"
        };
        cmd.args(["-c:v", vcodec]);
        if let Some(vk) = video_kbps {
            let rate = format!("{vk}k");
            if vcodec == "libx264" {
                cmd.args([
                    "-preset",
                    "veryfast",
                    "-b:v",
                    &rate,
                    "-maxrate",
                    &rate,
                    "-bufsize",
                    &format!("{}k", vk * 2),
                ]);
            } else if vcodec == "h264_videotoolbox" {
                cmd.args(["-b:v", &rate]);
            } else {
                cmd.args(["-b:v", &rate, "-crf", &crf_vp9.to_string()]);
            }
        } else if vcodec == "libx264" {
            cmd.args(["-preset", "veryfast", "-crf", &crf_x264.to_string()]);
        } else if vcodec == "h264_videotoolbox" {
            cmd.args(["-b:v", vt_bitrate]);
        } else {
            cmd.args(["-b:v", "0", "-crf", &crf_vp9.to_string()]);
        }
        cmd.args(["-c:a", "aac", "-b:a", &format!("{audio_kbps}k")]);
    }
    cmd.args(["-t", &format!("{total:.3}")]);
    cmd.args(["-f", target.mux, "-y"]).arg(&out);

    progress("encoding", 0, Some(100));
    let run = execute(cmd, "making film", total, &|_, done, _| {
        progress(
            "encoding",
            ((done as f64 / total.max(0.1)) * 100.0).min(99.0) as u32,
            Some(100),
        );
    });
    for p in &title_tmps {
        let _ = fs::remove_file(p);
    }
    let ok = run?;
    if !ok {
        return Err(FfError::damaged("the film could not be made"));
    }
    let slack = 0.25_f64.max(2.0 / fps);
    let check = super::verify(&out, &target, (usize::from(!is_gif), 0), (total, slack), progress)?;
    if check.width != u64::from(width)
        || check.height != u64::from(height)
        || check.duration <= 0.0
        || check.count(Kind::Video) != 1
        || !picture_reaches_end(&out, total, slack)?
    {
        return Err(FfError::verify("the saved film has a different size or duration"));
    }

    let mut warnings = Vec::new();
    if has_transition {
        warnings.push(ff_core::Warning::new("transitions-not-applied", ""));
    }
    if film.subtitles.iter().any(|s| !s.text.trim().is_empty()) {
        warnings.push(ff_core::Warning::new("subtitles-not-applied", ""));
    }

    let bytes = fs::metadata(&out)?.len();
    if let Some(limit) = max_bytes {
        if bytes > limit {
            return Err(FfError::SizeUnreachable {
                max_bytes: limit,
                smallest_bytes: bytes,
                width,
                height,
                quality: Some(q),
                dpi: None,
            });
        }
    }
    progress("done", 100, Some(100));
    Ok(vec![Produced {
        file: out,
        ext: target.ext.to_string(),
        part: String::new(),
        page: None,
        facts: OutputFacts {
            width: Some(width),
            height: Some(height),
            bytes,
            warnings,
            ..Default::default()
        },
    }])
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff_core::protocol::{Input, Work};
    use std::process::Command;

    fn have_ffmpeg() -> bool {
        super::super::engine("ffmpeg").is_ok()
    }

    fn make_clip(dir: &Path, name: &str, dur: f32) -> PathBuf {
        let p = dir.join(name);
        let status = Command::new("ffmpeg")
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=160x96:r=30",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=48000:cl=stereo",
                "-t",
                &format!("{dur}"),
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&p)
            .status()
            .unwrap();
        assert!(status.success());
        p
    }

    #[test]
    fn export_warns_when_transitions_are_not_applied() {
        if !have_ffmpeg() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let a = make_clip(dir.path(), "a.mp4", 0.4);
        let b = make_clip(dir.path(), "b.mp4", 0.4);
        let out = dir.path().join("out");
        fs::create_dir_all(&out).unwrap();
        let work = Work {
            inputs: vec![
                Input {
                    path: a,
                    name: "a.mp4".into(),
                    password: Default::default(),
                },
                Input {
                    path: b,
                    name: "b.mp4".into(),
                    password: Default::default(),
                },
            ],
            steps: vec![],
            out: out.clone(),
            threads: 1,
        };
        let film = film::Film {
            clips: vec![
                film::Clip {
                    input: 0,
                    to: 400,
                    into: film::Transition {
                        kind: film::TransitionKind::Fade,
                        seconds: 0.3,
                    },
                    ..Default::default()
                },
                film::Clip {
                    input: 1,
                    to: 400,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let made = make(&work, &film, "mp4", Some(1), None, &|_, _, _| {}).unwrap();
        assert_eq!(made.len(), 1);
        assert!(made[0]
            .facts
            .warnings
            .iter()
            .any(|w| w.code == "transitions-not-applied"));
        let leftovers: Vec<_> = fs::read_dir(&out)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with("title"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn random_films_keep_duration_and_tracks() {
        if !have_ffmpeg() {
            return;
        }
        if Command::new("ffprobe").arg("-version").output().is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let a = make_clip(dir.path(), "a.mp4", 0.4);
        let b = make_clip(dir.path(), "b.mp4", 0.3);
        let c = make_clip(dir.path(), "c.mp4", 0.5);
        let inputs = [a, b, c];
        let cases = [
            (vec![(0u32, 0u64, 400u64, 1.0f32)], 0.4f64),
            (vec![(0, 0, 200, 1.0), (1, 0, 300, 1.0)], 0.5f64),
            (vec![(0, 0, 400, 2.0), (2, 100, 500, 1.0)], 0.6f64),
            (vec![(1, 0, 300, 0.5), (0, 0, 200, 1.0)], 0.8f64),
            (vec![(2, 0, 0, 1.0)], 0.5f64),
        ];
        for (i, (clips, expected)) in cases.iter().enumerate() {
            let out = dir.path().join(format!("out{i}"));
            fs::create_dir_all(&out).unwrap();
            let work = Work {
                inputs: inputs
                    .iter()
                    .enumerate()
                    .map(|(n, p)| Input {
                        path: p.clone(),
                        name: format!("{n}.mp4"),
                        password: Default::default(),
                    })
                    .collect(),
                steps: vec![],
                out: out.clone(),
                threads: 1,
            };
            let film = film::Film {
                clips: clips
                    .iter()
                    .map(|(input, from, to, speed)| film::Clip {
                        input: *input,
                        from: *from,
                        to: *to,
                        speed: *speed,
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            };
            let made = make(&work, &film, "mp4", Some(1), None, &|_, _, _| {}).unwrap();
            let file = &made[0].file;
            let probe = Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-show_entries",
                    "format=duration",
                    "-of",
                    "default=noprint_wrappers=1:nokey=1",
                ])
                .arg(file)
                .output()
                .unwrap();
            let dur: f64 = String::from_utf8_lossy(&probe.stdout).trim().parse().unwrap();
            assert!((dur - expected).abs() < 0.35, "case {i}: dur {dur} expected {expected}");
            let streams = Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-show_entries",
                    "stream=codec_type",
                    "-of",
                    "default=noprint_wrappers=1:nokey=1",
                ])
                .arg(file)
                .output()
                .unwrap();
            let kinds = String::from_utf8_lossy(&streams.stdout);
            assert!(kinds.contains("video"), "case {i}: missing video");
            assert!(kinds.contains("audio"), "case {i}: missing audio");
            let leftovers: Vec<_> = fs::read_dir(&out)
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().starts_with("title"))
                .collect();
            assert!(leftovers.is_empty(), "case {i}: leftover temp files");
        }
    }
}
