//! Subtitles as text: read, moved in time, written again, and drawn as pictures for burning in.
//! The words are drawn by the same code as other text of the application, so the engine needs no fonts of its own.
use super::{engine, execute, ffmpeg, own_input, source::Source, streams::worded, Kind, Progress};
use ff_core::{FfError, Result};
use ff_imaging::overlay::render_svg;
use std::{
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

const MOST: usize = 10_000;
const LARGEST: u64 = 16 << 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

fn clock(s: &str) -> Option<f64> {
    let s = s.split_whitespace().next()?.replace(',', ".");
    let mut total = 0.;
    for part in s.split(':') {
        total = total * 60. + part.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.)?;
    }
    Some(total)
}

fn stamp(t: f64) -> String {
    let ms = (t.max(0.) * 1000.).round() as u64;
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

/// SubRip, which every other kind is turned into first.
pub fn read(text: &str) -> Vec<Cue> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut cues = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let Some((a, b)) = line.split_once("-->") else { continue };
        let (Some(start), Some(end)) = (clock(a), clock(b)) else {
            continue;
        };
        let mut words = Vec::new();
        while let Some(l) = lines.next_if(|l| !l.trim().is_empty()) {
            words.push(l);
        }
        if end > start && cues.len() < MOST {
            cues.push(Cue {
                start,
                end,
                text: words.join("\n"),
            });
        }
    }
    cues
}

pub fn write(cues: &[Cue]) -> String {
    cues.iter().enumerate().fold(String::new(), |mut out, (i, c)| {
        let _ = write!(
            out,
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            stamp(c.start),
            stamp(c.end),
            c.text
        );
        out
    })
}

/// The same as WebVTT, for pages on the web.
pub fn as_web(cues: &[Cue]) -> String {
    cues.iter().fold(String::from("WEBVTT\n\n"), |mut out, c| {
        let [a, b] = [c.start, c.end].map(|t| stamp(t).replace(',', "."));
        let _ = write!(out, "{a} --> {b}\n{}\n\n", c.text);
        out
    })
}

/// Tags such as <i> and the drawing commands of ASS don't belong on the picture.
fn plain(text: &str) -> String {
    let (mut out, mut inside) = (String::new(), None);
    for c in text.chars() {
        match (inside, c) {
            (None, '<') => inside = Some('>'),
            (None, '{') => inside = Some('}'),
            (Some(end), c) if c == end => inside = None,
            (None, c) => out.push(c),
            _ => {}
        }
    }
    out.replace("\\N", "\n").replace("\\h", " ")
}

/// The words of a subtitle track, or of a subtitle file.
pub fn of_track(source: &Source, nth: usize, dir: &Path) -> Result<Vec<Cue>> {
    let track = source
        .of(Kind::Text)
        .nth(nth)
        .ok_or_else(|| FfError::invalid("this video has no such subtitle track"))?;
    if !worded(&track.codec) {
        return Err(FfError::invalid(
            "these subtitles are pictures, not text, so they can’t be moved or saved as text",
        ));
    }
    let to = dir.join(format!("track-{nth}.srt"));
    let mut cmd = ffmpeg()?;
    super::local_input(&mut cmd, &source.path)?;
    cmd.args([
        "-map",
        &format!("0:{}", track.index),
        "-c:s",
        "subrip",
        "-f",
        "srt",
        "-y",
    ])
    .arg(&to);
    if !execute(cmd, "reading", 0., &|_, _, _| {})? {
        return Err(FfError::damaged("the subtitles could not be read"));
    }
    Ok(read(&fs::read_to_string(&to)?))
}

/// Old subtitle files name no encoding. One that isn't Unicode is read as Western European.
fn letters(b: &[u8]) -> String {
    let wide = |pick: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = b[2..].as_chunks::<2>().0.iter().map(|c| pick(*c)).collect();
        String::from_utf16_lossy(&units)
    };
    match b {
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        _ => std::str::from_utf8(b).map_or_else(|_| b.iter().map(|&c| c as char).collect(), str::to_owned),
    }
}

pub fn of_file(path: &Path, name: &str, dir: &Path) -> Result<Vec<Cue>> {
    if path.metadata()?.len() > LARGEST {
        return Err(FfError::invalid("this subtitle file is too large"));
    }
    let text = letters(&fs::read(path)?);
    let kind = match name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("ass" | "ssa") => "ass",
        Some("srt" | "vtt" | "txt") | None => "srt",
        _ => return Err(FfError::invalid("choose a subtitle file: SRT, VTT, ASS or SSA")),
    };
    let cues = if kind == "srt" {
        // WebVTT differs only in its heading and in the dot of its times, which is read as well.
        read(&text)
    } else {
        let (from, to) = (dir.join("captions.ass"), dir.join("captions.srt"));
        fs::write(&from, text.as_bytes())?;
        let mut cmd = engine("ffmpeg")?;
        cmd.arg("-nostdin");
        own_input(&mut cmd, &from, "ass");
        cmd.args(["-f", "srt", "-y"]).arg(&to);
        if !cmd.status()?.success() {
            return Err(FfError::damaged("the subtitles could not be read"));
        }
        read(&fs::read_to_string(&to)?)
    };
    if cues.is_empty() {
        return Err(FfError::invalid("no subtitles were found in this file"));
    }
    Ok(cues)
}

/// Moves cues to where their moment is in the result. One that lies in a removed part disappears.
pub fn moved(cues: &[Cue], shift: f64, place: impl Fn(f64, f64) -> Vec<(f64, f64)>) -> Vec<Cue> {
    let mut out: Vec<Cue> = cues
        .iter()
        .filter(|c| c.end + shift > 0.)
        .flat_map(|c| {
            place((c.start + shift).max(0.), c.end + shift)
                .into_iter()
                .filter(|(a, b)| b - a >= 0.04)
                .map(|(start, end)| Cue {
                    start,
                    end,
                    text: c.text.clone(),
                })
        })
        .collect();
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub kind: StyleKind,
    pub place: Place,
    pub size: Size,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StyleKind {
    Plain,
    Box,
    Soft,
    Outline,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    Bottom,
    Top,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Size {
    Small,
    Medium,
    Large,
}

impl Style {
    pub fn from_settings(kind: &str, place: &str, size: &str) -> Self {
        Self {
            kind: match kind {
                "box" => StyleKind::Box,
                "soft" => StyleKind::Soft,
                "outline" => StyleKind::Outline,
                _ => StyleKind::Plain,
            },
            place: if place == "top" { Place::Top } else { Place::Bottom },
            size: match size {
                "small" => Size::Small,
                "large" => Size::Large,
                _ => Size::Medium,
            },
        }
    }

    fn factor(self) -> f32 {
        match self.size {
            Size::Small => 0.042,
            Size::Medium => 0.055,
            Size::Large => 0.072,
        }
    }
}

const FONT: &str =
    r#"font-family="Liberation Sans, Noto Sans, Noto Sans Bengali, Arial, sans-serif" font-weight="700""#;

fn line_box(line: &str, w: u32, size: f32) -> Result<Option<(f32, f32, f32, f32)>> {
    let band_h = (size * 1.8).ceil().max(1.) as u32;
    let base = size * 1.1;
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{band_h}"><text x="{}" y="{base}" text-anchor="middle" font-size="{size}" {FONT} fill="#fff">{}</text></svg>"##,
        w as f32 / 2.,
        escape(line)
    );
    let rgba = render_svg(svg.as_bytes(), None, &mut vec![])?.to_rgba8();
    let bounds = rgba
        .enumerate_pixels()
        .filter(|(_, _, p)| p[3] > 0)
        .fold((w, band_h, 0u32, 0u32), |b, (x, y, _)| {
            (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y))
        });
    if bounds.0 > bounds.2 {
        return Ok(None);
    }
    Ok(Some((
        bounds.0 as f32,
        (bounds.2 + 1) as f32,
        bounds.1 as f32 - base,
        (bounds.3 + 1) as f32 - base,
    )))
}

fn picture(text: &str, (w, h): (u32, u32), size: f32, style: Style) -> Result<Vec<u8>> {
    // About as many letters as fit on a line, and never so many lines that they leave the strip.
    let most = ((w as f32 * 0.9 / (size * 0.52)) as usize).max(8);
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let mut now = String::new();
        for word in line.split_whitespace() {
            if !now.is_empty() && now.chars().count() + word.chars().count() >= most {
                lines.push(std::mem::take(&mut now));
            }
            if !now.is_empty() {
                now.push(' ');
            }
            now.push_str(word);
        }
        if !now.is_empty() {
            lines.push(now);
        }
    }
    let fits = (h as f32 / (size * 1.25)) as usize;
    lines.truncate(fits.max(1));
    let line_h = size * 1.25;
    let start_y = match style.place {
        Place::Bottom => h as f32 - size * 0.7 - (lines.len().saturating_sub(1)) as f32 * line_h,
        Place::Top => size * 1.2,
    };
    let mut spans = String::new();
    let mut boxes = String::new();
    for (i, l) in lines.iter().enumerate() {
        let y = start_y + i as f32 * line_h;
        let x = w as f32 / 2.;
        if matches!(style.kind, StyleKind::Box) {
            if let Some((left, right, top, bottom)) = line_box(l, w, size)? {
                let pad_x = size * 0.25;
                let bx = (left - pad_x).max(0.);
                let bw = ((right + pad_x).min(w as f32) - bx).max(0.);
                let by = (y - size * 0.92).min(y + top - size * 0.06).max(0.);
                let bb = (y + size * 0.23).max(y + bottom + size * 0.06).min(h as f32);
                let bh = (bb - by).max(0.);
                let br = size * 0.18;
                let _ = write!(
                    boxes,
                    "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"{:.1}\" fill=\"#000\" fill-opacity=\"0.72\"/>",
                    bx, by, bw, bh, br
                );
            }
        }
        let _ = write!(spans, r#"<tspan x="{x}" y="{y}">{}</tspan>"#, escape(l));
    }
    let text = match style.kind {
        StyleKind::Box => format!(r##"<text fill="#fff">{spans}</text>"##),
        StyleKind::Soft => format!(
            r##"<text fill="#000" fill-opacity="0.55" stroke="#000" stroke-opacity="0.35" stroke-width="{:.2}" stroke-linejoin="round">{spans}</text><text fill="#fff">{spans}</text>"##,
            size * 0.24
        ),
        StyleKind::Outline => format!(
            r##"<text fill="#000" stroke="#000" stroke-width="{:.2}" stroke-linejoin="round">{spans}</text><text fill="#fff">{spans}</text>"##,
            size * 0.22
        ),
        StyleKind::Plain => format!(
            r##"<text fill="#000" stroke="#000" stroke-width="{:.2}" stroke-linejoin="round">{spans}</text><text fill="#fff">{spans}</text>"##,
            size * 0.16
        ),
    };
    // The outline is a copy of its own underneath, so letters keep their shape on every background.
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><g text-anchor="middle" font-size="{size}" {FONT}>{boxes}{text}</g></svg>"##
    );
    let drawn = render_svg(svg.as_bytes(), None, &mut vec![])?;
    super::draw::png(&drawn)
}

/// Writes a picture for every change, and the list that shows each for as long as it lasts.
pub fn drawn(
    cues: &[Cue],
    (w, h): (u32, u32),
    total: f64,
    style: Style,
    dir: &Path,
    progress: &Progress<'_>,
) -> Result<PathBuf> {
    let size = (h as f32 * style.factor()).max(12.);
    let strip = (w, ((h as f32 * 0.4) as u32).max(16));
    let blank = "caption-none.png";
    fs::write(
        dir.join(blank),
        super::draw::png(&image::DynamicImage::new_rgba8(strip.0, strip.1))?,
    )?;
    let mut moments: Vec<f64> = cues
        .iter()
        .flat_map(|c| [c.start, c.end])
        .chain([0., total])
        .filter(|t| (0. ..=total).contains(t))
        .collect();
    moments.sort_by(f64::total_cmp);
    moments.dedup_by(|a, b| (*a - *b).abs() < 0.001);
    let mut list = String::from("ffconcat version 1.0\n");
    let mut made = std::collections::HashMap::<String, String>::new();
    for (i, pair) in moments.windows(2).enumerate() {
        progress("captions", i as u32, Some(moments.len() as u32));
        let middle = (pair[0] + pair[1]) / 2.;
        let text = cues
            .iter()
            .filter(|c| c.start <= middle && c.end > middle)
            .map(|c| plain(&c.text))
            .collect::<Vec<_>>()
            .join("\n");
        let file = if text.trim().is_empty() {
            blank.to_owned()
        } else if let Some(f) = made.get(&text) {
            f.clone()
        } else {
            let f = format!("caption-{i}.png");
            fs::write(dir.join(&f), picture(&text, strip, size, style)?)?;
            made.insert(text, f.clone());
            f
        };
        let _ = write!(list, "file {file}\nduration {:.6}\n", pair[1] - pair[0]);
    }
    let _ = writeln!(list, "file {blank}");
    let file = dir.join("captions.txt");
    fs::write(&file, list)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitles_are_read_moved_and_written_again() {
        let made = "WEBVTT\r\n\r\n00:01.000 --> 00:02.500 line:80%\r\nOne\r\ntwo\r\n\r\n00:00:04,000 --> 00:00:05,000\n<i>Three</i>\n";
        let cues = read(made);
        assert_eq!(cues.len(), 2);
        assert_eq!(
            (cues[0].start, cues[0].end, cues[0].text.as_str()),
            (1., 2.5, "One\ntwo")
        );
        assert_eq!(plain(&cues[1].text), "Three");
        assert_eq!(read(&write(&cues)), cues);
        let later = moved(&cues, -1.5, |a, b| vec![(a, b)]);
        assert_eq!((later[0].start, later[0].end), (0., 1.));
        assert_eq!(moved(&cues, -60., |a, b| vec![(a, b)]), vec![]);
        assert_eq!(letters(&[0xFF, 0xFE, b'a', 0, 0xE9, 0]), "aé");
        assert_eq!(letters(b"caf\xE9"), "café");
        assert!(read("9:99:x --> 1\nnothing").is_empty());
        assert_eq!(stamp(3661.2345), "01:01:01,235");
    }
}
