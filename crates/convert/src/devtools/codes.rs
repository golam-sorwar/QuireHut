//! QR, Code 39, Code 128 and EAN-13: payload preview, generation, decoding and dataset batches.
//! Payloads are only shown as data. Nothing is opened, visited or joined.
use ff_core::{DataTable, FfError, Result};
use image::{DynamicImage, GrayImage, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom, Write};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Symbology {
    Qr,
    Code39,
    Code128,
    Ean13,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PayloadKind {
    Text,
    Url,
    Wifi,
    Contact,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WifiPayload {
    pub ssid: String,
    pub password: String,
    pub security: String,
    pub hidden: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactPayload {
    pub full_name: String,
    pub phone: String,
    pub email: String,
    pub org: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PayloadPreview {
    pub kind: PayloadKind,
    pub fields: Vec<(String, String)>,
    pub note: String,
}
const NOTE: &str = "Preview only — links and networks are never opened automatically";

fn wifi_escape(s: &str) -> String {
    s.chars()
        .flat_map(|c| if "\\;,:\"".contains(c) { vec!['\\', c] } else { vec![c] })
        .collect()
}
fn wifi_unescape(s: &str) -> String {
    let mut out = String::new();
    let mut esc = false;
    for c in s.chars() {
        if esc {
            out.push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else {
            out.push(c);
        }
    }
    out
}
pub fn format_wifi_payload(w: &WifiPayload) -> Result<String> {
    if w.ssid.is_empty() {
        return Err(FfError::invalid("a Wi-Fi code needs a network name"));
    }
    let sec = match w.security.to_ascii_uppercase().as_str() {
        "" | "NONE" | "NOPASS" => "nopass",
        "WPA" | "WPA2" | "WPA3" => "WPA",
        "WEP" => "WEP",
        _ => return Err(FfError::invalid("use WPA, WEP or none for the security type")),
    };
    Ok(format!(
        "WIFI:T:{sec};S:{};P:{};H:{};;",
        wifi_escape(&w.ssid),
        // An open network has no password, whatever was left in the field.
        wifi_escape(if sec == "nopass" { "" } else { &w.password }),
        w.hidden
    ))
}
pub fn format_vcard_payload(c: &ContactPayload) -> Result<String> {
    if c.full_name.trim().is_empty() {
        return Err(FfError::invalid("a contact needs a name"));
    }
    // A comma or semicolon would otherwise split the value in the phone that reads the card.
    let clean = |s: &str| {
        let line = s.trim().replace("\r\n", " ").replace(['\r', '\n'], " ");
        line.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,")
    };
    // A field left empty is left out, so that a card carries only what was typed.
    let mut card = format!("BEGIN:VCARD\nVERSION:3.0\nFN:{}\n", clean(&c.full_name));
    for (name, value) in [("ORG", &c.org), ("EMAIL", &c.email), ("TEL", &c.phone)] {
        if !value.trim().is_empty() {
            card += &format!("{name}:{}\n", clean(value));
        }
    }
    Ok(card + "END:VCARD")
}
pub fn preview_payload(raw: &str) -> PayloadPreview {
    let mk = |kind, fields: Vec<(&str, String)>| PayloadPreview {
        kind,
        fields: fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        note: NOTE.into(),
    };
    if let Some(rest) = raw.strip_prefix("WIFI:") {
        let mut f = vec![];
        let mut cur = String::new();
        let mut esc = false;
        let mut parts = vec![];
        for c in rest.chars() {
            if esc {
                cur.push('\\');
                cur.push(c);
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == ';' {
                parts.push(std::mem::take(&mut cur));
            } else {
                cur.push(c);
            }
        }
        for p in parts {
            if let Some((k, v)) = p.split_once(':') {
                let name = match k {
                    "S" => "network",
                    "T" => "security",
                    "P" => "password",
                    "H" => "hidden",
                    _ => continue,
                };
                f.push((name, wifi_unescape(v)));
            }
        }
        return mk(PayloadKind::Wifi, f);
    }
    if raw.starts_with("BEGIN:VCARD") {
        let f = raw
            .lines()
            .filter_map(|l| l.split_once(':'))
            .filter_map(|(k, v)| {
                let n = match k {
                    "FN" => "name",
                    "ORG" => "organisation",
                    "TEL" => "phone",
                    "EMAIL" => "email",
                    _ => return None,
                };
                Some((n, wifi_unescape(v)))
            })
            .collect();
        return mk(PayloadKind::Contact, f);
    }
    let low = raw.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") {
        return mk(PayloadKind::Url, vec![("address", raw.to_owned())]);
    }
    mk(PayloadKind::Text, vec![("text", raw.to_owned())])
}

// ---- EAN-13 ----
const L: [&str; 10] = [
    "0001101", "0011001", "0010011", "0111101", "0100011", "0110001", "0101111", "0111011", "0110111", "0001011",
];
const PARITY: [&str; 10] = [
    "LLLLLL", "LLGLGG", "LLGGLG", "LLGGGL", "LGLLGG", "LGGLLG", "LGGGLL", "LGLGLG", "LGLGGL", "LGGLGL",
];
fn g_pattern(d: usize) -> String {
    L[d].chars().rev().map(|c| if c == '0' { '1' } else { '0' }).collect()
}
fn r_pattern(d: usize) -> String {
    L[d].chars().map(|c| if c == '0' { '1' } else { '0' }).collect()
}
pub fn ean13_check_digit(first_12: &str) -> Result<u8> {
    if first_12.len() != 12 || !first_12.bytes().all(|b| b.is_ascii_digit()) {
        return Err(FfError::invalid("an EAN-13 code starts with 12 digits"));
    }
    let sum: u32 = first_12
        .bytes()
        .enumerate()
        .map(|(i, b)| (b - b'0') as u32 * if i % 2 == 0 { 1 } else { 3 })
        .sum();
    Ok(((10 - sum % 10) % 10) as u8)
}
pub fn validate_ean13(code: &str) -> Result<String> {
    let c = code.trim();
    if !c.bytes().all(|b| b.is_ascii_digit()) {
        return Err(FfError::invalid("an EAN-13 code holds digits only"));
    }
    match c.len() {
        12 => Ok(format!("{c}{}", ean13_check_digit(c)?)),
        13 => {
            let d = ean13_check_digit(&c[..12])?;
            if c.as_bytes()[12] - b'0' == d {
                Ok(c.into())
            } else {
                Err(FfError::invalid(format!("the check digit is wrong; it should be {d}")))
            }
        }
        _ => Err(FfError::invalid("an EAN-13 code has 12 or 13 digits")),
    }
}
fn ean13_modules(code: &str) -> Result<Vec<bool>> {
    let code = validate_ean13(code)?;
    let d: Vec<usize> = code.bytes().map(|b| (b - b'0') as usize).collect();
    let mut s = String::from("101");
    for (i, p) in PARITY[d[0]].chars().enumerate() {
        s += &if p == 'L' {
            L[d[i + 1]].to_owned()
        } else {
            g_pattern(d[i + 1])
        };
    }
    s += "01010";
    for &x in &d[7..] {
        s += &r_pattern(x);
    }
    s += "101";
    Ok(s.chars().map(|c| c == '1').collect())
}

// ---- Code 128 (set B) ----
const C128: [&str; 106] = [
    "212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212", "221213", "221312",
    "231212", "112232", "122132", "122231", "113222", "123122", "123221", "223211", "221132", "221231", "213212",
    "223112", "312131", "311222", "321122", "321221", "312212", "322112", "322211", "212123", "212321", "232121",
    "111323", "131123", "131321", "112313", "132113", "132311", "211313", "231113", "231311", "112133", "112331",
    "132131", "113123", "113321", "133121", "313121", "211331", "231131", "213113", "213311", "213131", "311123",
    "311321", "331121", "312113", "312311", "332111", "314111", "221411", "431111", "111224", "111422", "121124",
    "121421", "141122", "141221", "112214", "112412", "122114", "122411", "142112", "142211", "241211", "221114",
    "413111", "241112", "134111", "111242", "121142", "121241", "114212", "124112", "124211", "411212", "421112",
    "421211", "212141", "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311",
    "113141", "114131", "311141", "411131", "211412", "211214", "211232",
];
const STOP: &str = "2331112";
fn widths_to_modules(w: &str, out: &mut Vec<bool>) {
    let mut dark = true;
    for c in w.bytes() {
        for _ in 0..(c - b'0') {
            out.push(dark);
        }
        dark = !dark;
    }
}
fn code128_modules(payload: &str) -> Result<Vec<bool>> {
    if payload.is_empty() || !payload.bytes().all(|b| (32..=126).contains(&b)) {
        return Err(FfError::invalid("Code 128 here holds printable ASCII characters only"));
    }
    // Longer bars are too wide for a scanner to take in at once.
    if payload.len() > 80 {
        return Err(FfError::invalid("a Code 128 barcode here holds up to 80 characters"));
    }
    let mut sum = 104u32;
    let mut m = vec![];
    widths_to_modules(C128[104], &mut m);
    for (i, b) in payload.bytes().enumerate() {
        let v = (b - 32) as u32;
        sum += v * (i as u32 + 1);
        widths_to_modules(C128[v as usize], &mut m);
    }
    widths_to_modules(C128[(sum % 103) as usize], &mut m);
    widths_to_modules(STOP, &mut m);
    Ok(m)
}

// ISO/IEC 16388 basic Code 39. Each symbol has five bars and four spaces, three of them wide.
// At eight pixels per module, 40 characters still fit the image reader's four-megapixel limit.
const CODE39_MAX: usize = 40;
const CODE39_DATA: &[u8; 43] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%";
const CODE39_GUARD: &str = "121121211";
const C39: [&str; 43] = [
    "111221211",
    "211211112",
    "112211112",
    "212211111",
    "111221112",
    "211221111",
    "112221111",
    "111211212",
    "211211211",
    "112211211",
    "211112112",
    "112112112",
    "212112111",
    "111122112",
    "211122111",
    "112122111",
    "111112212",
    "211112211",
    "112112211",
    "111122211",
    "211111122",
    "112111122",
    "212111121",
    "111121122",
    "211121121",
    "112121121",
    "111111222",
    "211111221",
    "112111221",
    "111121221",
    "221111112",
    "122111112",
    "222111111",
    "121121112",
    "221121111",
    "122121111",
    "121111212",
    "221111211",
    "122111211",
    "121212111",
    "121211121",
    "121112121",
    "111212121",
];

fn code39_modules(payload: &str) -> Result<Vec<bool>> {
    if payload.len() > CODE39_MAX || payload.trim().is_empty() {
        return Err(FfError::invalid("enter a Code 39 value up to 40 characters"));
    }
    let mut row = Vec::new();
    widths_to_modules(CODE39_GUARD, &mut row);
    for byte in payload.bytes() {
        let index = CODE39_DATA
            .iter()
            .position(|&b| b == byte)
            .ok_or_else(|| FfError::invalid("Code 39 accepts A–Z, digits, spaces and - . $ / + % only"))?;
        row.push(false);
        widths_to_modules(C39[index], &mut row);
    }
    row.push(false);
    widths_to_modules(CODE39_GUARD, &mut row);
    Ok(row)
}

fn decode_code39(runs: &[(bool, u32)]) -> Option<String> {
    for (i, pair) in runs.windows(2).enumerate() {
        // The start symbol begins with a narrow bar after at least ten clear modules.
        let unit = pair[1].1;
        if pair[0].0 || pair[0].1 < 10 * unit {
            continue;
        }
        let mut text = String::new();
        let (symbols, _) = runs[i + 1..].as_chunks::<10>();
        for (n, symbol) in symbols.iter().take(CODE39_MAX + 2).enumerate() {
            let mut widths = [0; 9];
            for (width, &(_, pixels)) in widths.iter_mut().zip(symbol) {
                // Allow small edge shifts and both 2:1 and 3:1 wide elements.
                *width = match 2 * pixels {
                    x if (unit..3 * unit).contains(&x) => b'1',
                    x if (3 * unit..=7 * unit).contains(&x) => b'2',
                    _ => 0,
                };
            }
            let guard = widths == CODE39_GUARD.as_bytes();
            let gap = symbol[9].1;
            if n > 0 && guard {
                if gap >= 10 * unit && !text.trim().is_empty() {
                    return Some(text);
                }
                break;
            }
            if 2 * gap < unit || gap > 3 * unit || (n == 0 && !guard) {
                break;
            }
            if n > 0 {
                let Some(index) = C39.iter().position(|p| p.as_bytes() == widths) else {
                    break;
                };
                text.push(char::from(CODE39_DATA[index]));
            }
        }
    }
    None
}

fn runs_of(row: &[bool]) -> Vec<(bool, u32)> {
    let mut v: Vec<(bool, u32)> = vec![];
    for &d in row {
        match v.last_mut() {
            Some(l) if l.0 == d => l.1 += 1,
            _ => v.push((d, 1)),
        }
    }
    v
}
fn quantise(runs: &[u32], total: u32) -> Option<Vec<u32>> {
    let unit = runs.iter().sum::<u32>() as f32 / total as f32;
    let q: Vec<u32> = runs
        .iter()
        .map(|r| ((*r as f32 / unit).round() as u32).max(1))
        .collect();
    (q.iter().sum::<u32>() == total).then_some(q)
}
fn decode_code128(runs: &[(bool, u32)]) -> Option<String> {
    for s in 0..runs.len() {
        if !runs[s].0 || s + 6 > runs.len() {
            continue;
        }
        let w: Vec<u32> = runs[s..s + 6].iter().map(|r| r.1).collect();
        let Some(q) = quantise(&w, 11) else { continue };
        let key: String = q.iter().map(|d| char::from(b'0' + *d as u8)).collect();
        if key != C128[104] {
            continue;
        }
        let (mut at, mut sum, mut pos) = (s + 6, 104u32, 1u32);
        let mut out = String::new();
        loop {
            if at + 6 > runs.len() {
                break;
            }
            let w: Vec<u32> = runs[at..at + 6].iter().map(|r| r.1).collect();
            let q = quantise(&w, 11)?;
            let k: String = q.iter().map(|d| char::from(b'0' + *d as u8)).collect();
            let v = C128.iter().position(|p| *p == k)? as u32;
            at += 6;
            // Look ahead: is the next thing the stop pattern? Then this symbol is the checksum.
            if at + 7 <= runs.len() {
                let w2: Vec<u32> = runs[at..at + 7].iter().map(|r| r.1).collect();
                if quantise(&w2, 13)
                    .is_some_and(|q| q.iter().map(|d| char::from(b'0' + *d as u8)).collect::<String>() == STOP)
                {
                    return (v == sum % 103 && !out.is_empty()).then_some(out);
                }
            }
            if v > 94 {
                return None;
            }
            out.push(char::from(32 + v as u8));
            sum += v * pos;
            pos += 1;
        }
    }
    None
}
fn decode_ean13(runs: &[(bool, u32)]) -> Option<String> {
    for s in 0..runs.len() {
        if !runs[s].0 || s + 59 > runs.len() {
            continue;
        }
        let r: Vec<u32> = runs[s..s + 59].iter().map(|r| r.1).collect();
        let unit = r.iter().sum::<u32>() as f32 / 95.0;
        let mut at = 0;
        let take = |at: &mut usize, n: usize| -> Option<Vec<u32>> {
            let q: Vec<u32> = r[*at..*at + n]
                .iter()
                .map(|x| ((*x as f32 / unit).round() as u32).max(1))
                .collect();
            *at += n;
            Some(q)
        };
        if take(&mut at, 3)? != [1, 1, 1] {
            continue;
        }
        let pat = |q: &[u32], mut dark: bool| -> String {
            let mut s = String::new();
            for w in q {
                s += &(if dark { "1" } else { "0" }).repeat(*w as usize);
                dark = !dark;
            }
            s
        };
        let mut digits = vec![];
        let mut parity = String::new();
        let mut ok = true;
        for _ in 0..6 {
            // The start guard ends on a dark bar, so the left half begins on white.
            let p = pat(&take(&mut at, 4)?, false);
            if let Some(d) = (0..10).find(|d| L[*d] == p) {
                digits.push(d);
                parity.push('L');
            } else if let Some(d) = (0..10).find(|d| g_pattern(*d) == p) {
                digits.push(d);
                parity.push('G');
            } else {
                ok = false;
                break;
            }
        }
        if !ok || take(&mut at, 5)? != [1, 1, 1, 1, 1] {
            continue;
        }
        let first = PARITY.iter().position(|p| *p == parity)?;
        for _ in 0..6 {
            // The centre guard ends on white, so the right half begins on a dark bar.
            let p = pat(&take(&mut at, 4)?, true);
            match (0..10).find(|d| r_pattern(*d) == p) {
                Some(d) => digits.push(d),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok || take(&mut at, 3)? != [1, 1, 1] {
            continue;
        }
        let code: String = std::iter::once(first)
            .chain(digits)
            .map(|d| char::from(b'0' + d as u8))
            .collect();
        if validate_ean13(&code).is_ok() {
            return Some(code);
        }
    }
    None
}

// ---- Rendering ----
pub struct GeneratedCode {
    pub symbology: Symbology,
    pub payload: String,
    pub svg: String,
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub preview: PayloadPreview,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedCode {
    pub symbology: Symbology,
    pub payload: String,
}
pub struct InvalidCodeRecord {
    pub row: usize,
    pub value: String,
    pub reason: String,
}
pub struct BatchCodeResult {
    pub items: Vec<GeneratedCode>,
    pub invalid: Vec<InvalidCodeRecord>,
    pub sheet_pdf: Option<Vec<u8>>,
}

fn render_svg(grid: &[Vec<bool>], scale: u32, quiet: u32) -> String {
    let (h, w) = (grid.len() as u32, grid[0].len() as u32);
    let (iw, ih) = ((w + 2 * quiet) * scale, (h + 2 * quiet) * scale);
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {}\" width=\"{iw}\" height=\"{ih}\" shape-rendering=\"crispEdges\"><rect width=\"100%\" height=\"100%\" fill=\"#fff\"/>",
        w + 2 * quiet,
        h + 2 * quiet
    );
    // A barcode repeats one row. A single tall bar avoids thousands of identical rectangles per copy.
    let height = if grid.iter().all(|r| *r == grid[0]) { h } else { 1 };
    for (y, row) in grid.iter().enumerate().step_by(height as usize) {
        for (x, &d) in row.iter().enumerate() {
            if !d {
                continue;
            }
            svg += &format!(
                "<rect x=\"{}\" y=\"{}\" width=\"1\" height=\"{height}\"/>",
                x as u32 + quiet,
                y as u32 + quiet
            );
        }
    }
    svg += "</svg>";
    svg
}

fn raster(grid: &[Vec<bool>], scale: u32, quiet: u32) -> RgbaImage {
    let (h, w) = (grid.len() as u32, grid[0].len() as u32);
    let (iw, ih) = ((w + 2 * quiet) * scale, (h + 2 * quiet) * scale);
    let mut img = RgbaImage::from_pixel(iw, ih, Rgba([255, 255, 255, 255]));
    for (y, row) in grid.iter().enumerate() {
        for (x, &d) in row.iter().enumerate() {
            if !d {
                continue;
            }
            for dy in 0..scale {
                for dx in 0..scale {
                    img.put_pixel(
                        (x as u32 + quiet) * scale + dx,
                        (y as u32 + quiet) * scale + dy,
                        Rgba([0, 0, 0, 255]),
                    );
                }
            }
        }
    }
    img
}
fn png(img: &RgbaImage) -> Result<Vec<u8>> {
    let mut c = std::io::Cursor::new(vec![]);
    img.write_to(&mut c, image::ImageFormat::Png)
        .map_err(|_| FfError::damaged("code image"))?;
    Ok(c.into_inner())
}

pub(super) struct Modules {
    pub grid: Vec<Vec<bool>>,
    pub quiet: u32,
    payload: String,
}

pub(super) fn modules(symbology: Symbology, payload: &str) -> Result<Modules> {
    let (grid, quiet, payload) = match symbology {
        Symbology::Qr => {
            let q = qrcode::QrCode::new(payload.as_bytes())
                .map_err(|_| FfError::invalid("this text is too long for a QR code"))?;
            let w = q.width();
            let colors = q.to_colors();
            let grid = (0..w)
                .map(|y| (0..w).map(|x| colors[y * w + x] == qrcode::Color::Dark).collect())
                .collect();
            (grid, 4, payload.to_owned())
        }
        Symbology::Code39 => {
            let row = code39_modules(payload)?;
            // Keep bar height at least 15% of the symbol length, even on long labels.
            let height = (row.len() * 15).div_ceil(100).max(40);
            (vec![row; height], 10, payload.to_owned())
        }
        Symbology::Code128 => {
            let m = code128_modules(payload)?;
            (vec![m; 40], 10, payload.to_owned())
        }
        Symbology::Ean13 => {
            let full = validate_ean13(payload)?;
            // The margin on the left of an EAN-13 code has to be 11 modules wide.
            (vec![ean13_modules(&full)?; 40], 11, full)
        }
    };
    Ok(Modules { grid, quiet, payload })
}

pub fn generate_code(symbology: Symbology, payload: &str, scale: u32) -> Result<GeneratedCode> {
    let scale = scale.clamp(1, 32);
    let Modules { grid, quiet, payload } = modules(symbology, payload)?;
    let img = raster(&grid, scale, quiet);
    Ok(GeneratedCode {
        symbology,
        preview: preview_payload(&payload),
        payload,
        svg: render_svg(&grid, scale, quiet),
        png: png(&img)?,
        width: img.width(),
        height: img.height(),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeArchive<'a> {
    symbology: Symbology,
    archive: &'a str,
    #[serde(borrow)]
    records: Vec<ArchiveRow<'a>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchiveRow<'a> {
    row: usize,
    payload: &'a str,
    copies: usize,
}

impl CodeArchive<'_> {
    /// Only one image is in memory at a time. The destination is a private staging file.
    pub fn write(&self, output: impl Read + Write + Seek, scale: u32) -> Result<usize> {
        const LIMIT: u64 = 64 << 20;
        let too_large = || FfError::invalid("Split the batch. Images and the ZIP must each total at most 64 MiB.");
        let bad = || FfError::damaged("The code images in the ZIP could not be verified.");
        if !matches!(self.archive, "svg" | "png") || !(1..=500).contains(&self.records.len()) {
            return Err(FfError::invalid("Choose SVG or PNG and 1 to 500 rows."));
        }
        let mut previous = 0;
        let mut total = 0;
        for r in &self.records {
            if r.row <= previous
                || !(1..=100).contains(&r.copies)
                || r.payload.len() > 4096
                || r.payload.trim().is_empty()
            {
                return Err(FfError::invalid(format!(
                    "Check the value, row number and copies for row {}.",
                    r.row
                )));
            }
            previous = r.row;
            total += r.copies;
        }
        if total > 5000 {
            return Err(FfError::invalid("Use at most 5,000 images per ZIP."));
        }

        let scale = scale.clamp(1, 8);
        let mut writer = ZipWriter::new(output);
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default());
        let mut remaining = LIMIT;
        let mut expected = Vec::with_capacity(total);
        for r in &self.records {
            let invalid = || FfError::invalid(format!("Row {} cannot be encoded. Check its length and format.", r.row));
            let Modules { grid, quiet, payload } = modules(self.symbology, r.payload).map_err(|_| invalid())?;
            if payload != r.payload {
                return Err(invalid());
            }
            let data = if self.archive == "svg" {
                render_svg(&grid, scale, quiet).into_bytes()
            } else {
                png(&raster(&grid, scale, quiet))?
            };
            let size = data.len() as u64;
            remaining = remaining.checked_sub(size * r.copies as u64).ok_or_else(too_large)?;
            let crc = crc32fast::hash(&data);
            for copy in 1..=r.copies {
                let name = format!("row-{:04}-copy-{copy:03}.{}", r.row, self.archive);
                writer.start_file(&name, options).map_err(|_| bad())?;
                writer.write_all(&data)?;
                expected.push((name, size, crc));
            }
        }
        let mut file = writer.finish().map_err(|_| bad())?;
        file.flush()?;
        if file.seek(SeekFrom::End(0))? > LIMIT {
            return Err(too_large());
        }
        file.rewind()?;
        let mut zip = ZipArchive::new(file).map_err(|_| bad())?;
        if zip.len() != total {
            return Err(bad());
        }
        for (i, (name, size, crc)) in expected.into_iter().enumerate() {
            let entry = zip.by_index(i).map_err(|_| bad())?;
            // Read to EOF so the ZIP reader verifies the contents against the declared CRC as well.
            if entry.name().map_err(|_| bad())? != name
                || entry.size() != size
                || entry.crc32() != crc
                || std::io::copy(&mut entry.take(size + 1), &mut std::io::sink())? != size
            {
                return Err(bad());
            }
        }
        Ok(total)
    }
}

pub fn decode_image(img: &DynamicImage) -> Result<Vec<DecodedCode>> {
    let gray: GrayImage = img.to_luma8();
    let (w, h) = (gray.width() as usize, gray.height() as usize);
    let mut found: Vec<DecodedCode> = vec![];
    let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| gray.get_pixel(x as u32, y as u32)[0]);
    for g in prepared.detect_grids() {
        if let Ok((_, text)) = g.decode() {
            found.push(DecodedCode {
                symbology: Symbology::Qr,
                payload: text,
            });
        }
    }
    for y in (0..h).step_by((h / 12).max(1)) {
        let row: Vec<bool> = (0..w).map(|x| gray.get_pixel(x as u32, y as u32)[0] < 128).collect();
        let runs = runs_of(&row);
        let barcode = decode_code39(&runs)
            .map(|p| (Symbology::Code39, p))
            .or_else(|| decode_ean13(&runs).map(|p| (Symbology::Ean13, p)))
            .or_else(|| decode_code128(&runs).map(|p| (Symbology::Code128, p)));
        if let Some((symbology, payload)) = barcode {
            let d = DecodedCode { symbology, payload };
            if !found.contains(&d) {
                found.push(d);
            }
        }
    }
    Ok(found)
}

pub fn generate_from_table(
    table: &DataTable,
    column: &str,
    symbology: Symbology,
    label_column: Option<&str>,
    printable_sheet: bool,
) -> Result<BatchCodeResult> {
    let at = table
        .headers
        .iter()
        .position(|h| h == column)
        .ok_or_else(|| FfError::invalid(format!("the data has no column “{column}”")))?;
    let label_at = label_column.and_then(|l| table.headers.iter().position(|h| h == l));
    let (mut items, mut invalid, mut labels) = (vec![], vec![], vec![]);
    for r in &table.rows {
        let raw = r.cells.get(at).map(String::as_str).unwrap_or("");
        let v = if symbology == Symbology::Code39 {
            raw
        } else {
            raw.trim()
        };
        if v.is_empty() {
            invalid.push(InvalidCodeRecord {
                row: r.source_row,
                value: v.into(),
                reason: "empty value".into(),
            });
            continue;
        }
        match generate_code(symbology, v, 4) {
            Ok(c) => {
                labels.push(
                    label_at
                        .and_then(|i| r.cells.get(i))
                        .cloned()
                        .unwrap_or_else(|| c.payload.clone()),
                );
                items.push(c);
            }
            Err(e) => invalid.push(InvalidCodeRecord {
                row: r.source_row,
                value: v.into(),
                reason: e.to_string(),
            }),
        }
    }
    let sheet_pdf = if printable_sheet && !items.is_empty() {
        Some(sheet(&items, &labels)?)
    } else {
        None
    };
    Ok(BatchCodeResult {
        items,
        invalid,
        sheet_pdf,
    })
}

/// A4 pages with codes in a grid, as one picture per page inside a PDF.
fn sheet(items: &[GeneratedCode], _labels: &[String]) -> Result<Vec<u8>> {
    const COLS: usize = 3;
    const ROWS: usize = 4;
    let (cw, ch) = (600u32, 500u32);
    let mut doc = ff_pdf::Doc::blank();
    let mut ids = vec![];
    for chunk in items.chunks(COLS * ROWS) {
        let mut page = RgbaImage::from_pixel(cw * COLS as u32, ch * ROWS as u32, Rgba([255, 255, 255, 255]));
        for (i, it) in chunk.iter().enumerate() {
            let img = image::load_from_memory(&it.png)
                .map_err(|_| FfError::damaged("code"))?
                .to_rgba8();
            let s = (cw - 40) as f32 / img.width() as f32;
            let s = s.min((ch - 40) as f32 / img.height() as f32).min(1.0);
            let small = image::imageops::resize(
                &img,
                ((img.width() as f32 * s) as u32).max(1),
                ((img.height() as f32 * s) as u32).max(1),
                image::imageops::FilterType::Nearest,
            );
            let (x, y) = ((i % COLS) as u32 * cw + 20, (i / COLS) as u32 * ch + 20);
            image::imageops::overlay(&mut page, &small, x as i64, y as i64);
        }
        ids.push(ff_pdf::images::image_page(
            &mut doc,
            &png(&page)?,
            Some([595.28, 841.89]),
            36.0,
        )?);
    }
    doc.set_pages(&ids)?;
    doc.save()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(c: &GeneratedCode) -> Vec<DecodedCode> {
        decode_image(&image::load_from_memory(&c.png).unwrap()).unwrap()
    }

    fn row_of(modules: &[bool]) -> String {
        modules.iter().map(|&d| if d { '1' } else { '0' }).collect()
    }

    #[test]
    fn zip_keeps_repeated_ids_and_copies_separate_and_matches_single_images() {
        let payload = " 00A-Z .$/+% ";
        let single = generate_code(Symbology::Code39, payload, 2).unwrap();
        for (archive, bytes) in [("svg", single.svg.as_bytes()), ("png", single.png.as_slice())] {
            let data = serde_json::json!({"symbology":"code39", "archive":archive, "records":[
                {"row":2,"payload":payload,"copies":2}, {"row":10001,"payload":payload,"copies":1}
            ]});
            let batch = CodeArchive::deserialize(&data).unwrap();
            let mut output = std::io::Cursor::new(Vec::new());
            assert_eq!(batch.write(&mut output, 2).unwrap(), 3);
            let mut opened = ZipArchive::new(output).unwrap();
            assert_eq!(opened.len(), 3);
            for stem in ["row-0002-copy-001", "row-0002-copy-002", "row-10001-copy-001"] {
                let mut file = opened.by_name(&format!("{stem}.{archive}")).unwrap();
                let mut saved = Vec::new();
                file.read_to_end(&mut saved).unwrap();
                assert_eq!(saved, bytes);
            }
        }
    }

    #[test]
    fn zip_rejects_ambiguous_rows_invalid_ids_and_excessive_copies_or_bytes() {
        use serde_json::json;
        let row = |n: usize, value: &str, copies: usize| json!({"row":n,"payload":value,"copies":copies});
        let write = |symbology: &str, records: Vec<serde_json::Value>| {
            let data = json!({"symbology":symbology, "archive":"svg", "records":records});
            CodeArchive::deserialize(&data)
                .unwrap()
                .write(std::io::Cursor::new(Vec::new()), 2)
        };
        let good = row(1, "0001", 1);
        for invalid in [row(1, "0002", 1), row(2, "*", 1), row(2, "A", 0), row(2, "A", 101)] {
            assert!(write("code39", vec![good.clone(), invalid]).is_err());
        }
        assert!(write("ean13", vec![row(1, "400638133393", 1)]).is_err());
        assert!(write("qr", (1..=51).map(|i| row(i, "A", 100)).collect()).is_err());
        let dense = "a".repeat(2300);
        let error = write("qr", vec![row(1, &dense, 100)]).unwrap_err();
        assert!(error.to_string().contains("64 MiB"));
    }

    /// The expected rows were made by other encoders, so a change to the tables here shows.
    #[test]
    fn modules_match_other_encoders() {
        assert_eq!(
            row_of(&ean13_modules("4006381333931").unwrap()),
            "10100011010100111010111101111010001001011001101010100001010000101000010111010010000101100110101"
        );
        assert_eq!(
            row_of(&code128_modules("QuireHut").unwrap()),
            "110100100001101000111010011110010100001101001001001111010110010000110001010001001111001010011110100100011011101100011101011"
        );
        assert_eq!(
            row_of(&code39_modules("00A-Z").unwrap()),
            "100101101101010100110110101010011011010110101001011010010101101101001101101010100101101101"
        );
        let code = generate_code(Symbology::Qr, "quire", 1).unwrap();
        let img = image::load_from_memory(&code.png).unwrap().to_luma8();
        let grid: Vec<String> = (4..25)
            .map(|y| row_of(&(4..25).map(|x| img.get_pixel(x, y)[0] < 128).collect::<Vec<_>>()))
            .collect();
        assert_eq!(grid, QUIRE_QR);
    }

    const QUIRE_QR: [&str; 21] = [
        "111111101010001111111",
        "100000101100101000001",
        "101110100000001011101",
        "101110101001001011101",
        "101110100111001011101",
        "100000100101101000001",
        "111111101010101111111",
        "000000001001100000000",
        "101101110001101001011",
        "110100010011111001111",
        "111110100101000000011",
        "000011000011001111000",
        "001001110010100100000",
        "000000001111001001110",
        "111111101011100101000",
        "100000101000000111110",
        "101110100010111110111",
        "101110101001001010010",
        "101110101010101100000",
        "100000100010010100001",
        "111111101110010110100",
    ];

    /// The page writes the same text for the same fields; its tests hold the same two strings.
    #[test]
    fn writes_wifi_and_contact_text_as_the_page_does() {
        let wifi = format_wifi_payload(&WifiPayload {
            ssid: "Net;1".into(),
            password: "left over".into(),
            security: "nopass".into(),
            hidden: false,
        });
        assert_eq!(wifi.unwrap(), "WIFI:T:nopass;S:Net\\;1;P:;H:false;;");
        let card = format_vcard_payload(&ContactPayload {
            full_name: " Sam ".into(),
            phone: "555 01".into(),
            email: "s@example.com".into(),
            org: "Acme".into(),
        });
        assert_eq!(
            card.unwrap(),
            "BEGIN:VCARD\nVERSION:3.0\nFN:Sam\nORG:Acme\nEMAIL:s@example.com\nTEL:555 01\nEND:VCARD"
        );
    }

    #[test]
    fn a_contact_keeps_commas_and_semicolons_in_one_value() {
        let card = format_vcard_payload(&ContactPayload {
            full_name: "Sam, the\\second".into(),
            phone: String::new(),
            email: String::new(),
            org: "Acme; Sales".into(),
        })
        .unwrap();
        assert!(card.contains("FN:Sam\\, the\\\\second\n"));
        assert!(card.contains("ORG:Acme\\; Sales\n"));
        let shown = preview_payload(&card).fields;
        assert!(shown.iter().any(|(_, v)| v == "Acme; Sales"));
        assert!(shown.iter().any(|(_, v)| v == "Sam, the\\second"));
    }

    #[test]
    fn a_contact_leaves_out_what_was_not_given() {
        let card = format_vcard_payload(&ContactPayload {
            full_name: "Sam".into(),
            phone: String::new(),
            email: " ".into(),
            org: String::new(),
        })
        .unwrap();
        assert_eq!(card, "BEGIN:VCARD\nVERSION:3.0\nFN:Sam\nEND:VCARD");
    }

    #[test]
    fn an_ean13_code_has_the_margin_a_scanner_needs() {
        let code = generate_code(Symbology::Ean13, "4006381333931", 1).unwrap();
        assert_eq!(code.width, 11 + 95 + 11);
    }

    #[test]
    fn a_barcode_too_wide_to_scan_is_refused() {
        assert!(generate_code(Symbology::Code128, &"x".repeat(80), 1).is_ok());
        assert!(generate_code(Symbology::Code128, &"x".repeat(81), 1).is_err());
    }

    #[test]
    fn code39_keeps_spaces_and_zeros_and_never_converts_unsupported_characters() {
        for text in [" 00A-Z .$/+% ", "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-.$/"] {
            let c = generate_code(Symbology::Code39, text, 2).unwrap();
            assert_eq!(c.width as usize, 2 * (20 + (text.len() + 2) * 13 - 1));
            assert!(decode(&c)
                .iter()
                .any(|d| d.symbology == Symbology::Code39 && d.payload == text));
        }
        for bad in ["", " ", "abc", "*", "A*B", "É", "A\t", &"0".repeat(41)] {
            assert!(code39_modules(bad).is_err());
        }
    }

    #[test]
    fn code39_requires_both_guards_and_clear_margins() {
        let mut row = vec![false; 10];
        row.extend(code39_modules("A").unwrap());
        row.extend([false; 10]);
        let mut runs = runs_of(&row);
        assert_eq!(decode_code39(&runs).as_deref(), Some("A"));
        runs[0].1 = 9;
        assert_eq!(decode_code39(&runs), None);
        runs[0].1 = 10;
        runs.pop();
        assert_eq!(decode_code39(&runs), None);
        runs.truncate(21);
        runs[20].1 = 10;
        assert_eq!(decode_code39(&runs), None);
    }

    #[test]
    fn qr_round_trips_unicode_wifi_and_vcard() {
        let wifi = format_wifi_payload(&WifiPayload {
            ssid: "Café;Net".into(),
            password: "pa:ss".into(),
            security: "WPA2".into(),
            hidden: false,
        })
        .unwrap();
        let card = format_vcard_payload(&ContactPayload {
            full_name: "Ada".into(),
            phone: "+1555".into(),
            email: "a@x.org".into(),
            org: "X".into(),
        })
        .unwrap();
        for p in [
            "https://example.org/a?b=1",
            "বাংলা লেখা ✓ café",
            wifi.as_str(),
            card.as_str(),
        ] {
            let c = generate_code(Symbology::Qr, p, 6).unwrap();
            let d = decode(&c);
            assert_eq!(d.first().map(|x| x.payload.as_str()), Some(p), "{p}");
        }
        let pv = preview_payload(&wifi);
        assert_eq!(pv.kind, PayloadKind::Wifi);
        assert!(pv.fields.contains(&("network".into(), "Café;Net".into())) && pv.note.contains("never opened"));
    }

    #[test]
    fn code128_round_trips_through_an_independent_scanline_decoder() {
        for p in ["QuireHut-42", "A", "Hello, World! ~"] {
            let c = generate_code(Symbology::Code128, p, 3).unwrap();
            assert!(
                decode(&c)
                    .iter()
                    .any(|d| d.symbology == Symbology::Code128 && d.payload == p),
                "{p}"
            );
        }
        assert!(generate_code(Symbology::Code128, "tab\there", 2).is_err());
    }

    #[test]
    fn ean13_validates_check_digits_and_round_trips() {
        assert_eq!(validate_ean13("400638133393").unwrap(), "4006381333931");
        assert!(validate_ean13("4006381333932").is_err());
        assert!(validate_ean13("12345").is_err());
        let c = generate_code(Symbology::Ean13, "4006381333931", 3).unwrap();
        assert!(decode(&c)
            .iter()
            .any(|d| d.symbology == Symbology::Ean13 && d.payload == "4006381333931"));
        let c = generate_code(Symbology::Ean13, "590123412345", 3).unwrap();
        assert_eq!(c.payload, "5901234123457");
        assert!(decode(&c).iter().any(|d| d.payload == "5901234123457"));
    }

    #[test]
    fn a_dataset_reports_invalid_rows_apart_and_makes_a_printable_pdf() {
        let row = |n: usize, v: &str| ff_core::DataRow {
            source_row: n,
            cells: vec![v.into()],
            formulas: vec![],
            doubtful: vec![],
        };
        let table = ff_core::DataTable {
            source_name: "t".into(),
            source_kind: ff_core::DataSourceKind::Csv,
            sheet_name: None,
            available_sheets: vec![],
            delimiter: None,
            encoding: "UTF-8".into(),
            date_convention: "1900".into(),
            headers: vec!["ean".into()],
            columns: vec![],
            rows: vec![
                row(2, "4006381333931"),
                row(3, "4006381333932"),
                row(4, ""),
                row(5, "5901234123457"),
            ],
            warnings: vec![],
        };
        let r = generate_from_table(&table, "ean", Symbology::Ean13, None, true).unwrap();
        assert_eq!(r.items.len(), 2);
        assert_eq!(r.invalid.iter().map(|i| i.row).collect::<Vec<_>>(), [3, 4]);
        let pdf = r.sheet_pdf.unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(generate_from_table(&table, "missing", Symbology::Qr, None, false).is_err());
    }
}
