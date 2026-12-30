//! Safe record boundaries are located before parallel parsing. Even an escaped double quote
//! next to a line break cannot split a record between readers.
use super::store::{limit, Row, Span, Store, MAX_BYTES, MAX_CELL, MAX_COLUMNS, MAX_ROWS, MAX_SPANS, PREVIEW, TEXT};
use crate::data::{import, transform};
use ff_core::{DataCellType, DataImportOptions, DataRow, FfError, Result, SheetKind, SheetLook};
use std::io::{Read, Seek, SeekFrom};

/// A column of versions such as 1.10 can look just like a column of prices.
pub(super) fn kinds<'a>(
    columns: usize,
    sample: &[DataRow],
    dates: &str,
    heading: impl Fn(usize) -> &'a str,
) -> Vec<SheetKind> {
    const LABELS: [&str; 8] = [
        "id",
        "ids",
        "identifier",
        "identifiers",
        "code",
        "codes",
        "version",
        "versions",
    ];
    transform::infer_columns(&vec![String::new(); columns], sample, dates)
        .into_iter()
        .map(|meta| {
            // Plain integer keys still participate in numeric lookups. Padded and
            // long keys have already been classified as text by inference.
            if meta.inferred != DataCellType::Number
                && heading(meta.index)
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|word| !word.is_empty() && LABELS.iter().any(|label| word.eq_ignore_ascii_case(label)))
            {
                return SheetKind::Text;
            }
            match meta.inferred {
                DataCellType::Number | DataCellType::Decimal => SheetKind::Number,
                DataCellType::Date => SheetKind::Date,
                DataCellType::Boolean => SheetKind::Boolean,
                _ => SheetKind::Text,
            }
        })
        .collect()
}

/// A late code or a decimal too precise for Excel must not inherit the sample's number type.
pub(super) fn cell_kind(kind: &SheetKind, raw: &str) -> SheetKind {
    match kind {
        SheetKind::Number if super::formula::number(raw).is_err() => SheetKind::Text,
        _ => kind.clone(),
    }
}

pub(super) fn read(
    mut input: impl Read + Seek,
    name: &str,
    kind: &str,
    options: &DataImportOptions,
    preview: bool,
) -> Result<Store> {
    let len = input.seek(SeekFrom::End(0))?;
    if !preview && len > MAX_BYTES as u64 {
        return Err(limit());
    }
    input.rewind()?;
    let count = len.min(if preview { 1 << 20 } else { MAX_BYTES as u64 }) as usize;
    let mut bytes = Vec::with_capacity(count);
    input.take(count as u64).read_to_end(&mut bytes)?;
    let partial = (count as u64) < len;
    let mut warnings = Vec::new();
    if partial {
        if let Err(e) = std::str::from_utf8(&bytes) {
            if e.error_len().is_none() {
                bytes.truncate(e.valid_up_to())
            }
        }
    }
    let (text, encoding) = if options.encoding.is_none() && !bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        match String::from_utf8(bytes) {
            Ok(text) => (text, "utf-8".into()),
            Err(e) => import::decode_text(e.as_bytes(), None, &mut warnings)?,
        }
    } else {
        import::decode_text(&bytes, options.encoding.as_deref(), &mut warnings)?
    };
    if text.len() > MAX_BYTES {
        return Err(limit());
    }
    let sep = options
        .delimiter
        .unwrap_or_else(|| import::detect_delimiter(&text, Some(kind)));
    if !sep.is_ascii() || matches!(sep, '\n' | '\r' | '"') {
        return Err(FfError::invalid("Choose a comma, tab or another single separator."));
    }
    let mut store = Store::empty(name, kind);
    store.sheet.encoding = encoding;
    store.sheet.delimiter = Some(sep.into());
    store.sheet.date_convention = options.date_convention.clone().unwrap_or_else(|| "ymd".into());
    store.sheet.looks.push(SheetLook {
        font: String::new(),
        size: 13.,
        bold: false,
        italic: false,
        colour: None,
        fill: None,
        align: "left".into(),
        underline: false,
        strike: false,
        valign: "bottom".into(),
        wrap: false,
        turn: 0,
        tick: false,
        edges: Default::default(),
    });
    if !warnings.is_empty() {
        store
            .summary
            .notices
            .push("Some characters may look different. Check the encoding.".into())
    }
    let by = sep as u8;
    let splits = boundaries(text.as_bytes(), by);
    let mut chunks = std::thread::scope(|scope| {
        let segments = splits.windows(2);
        if segments.len() == 1 {
            return Ok(vec![parse(&text, 0, by, preview, partial)?]);
        }
        let mut jobs = Vec::new();
        for pair in segments {
            let at = pair[0];
            let slice = &text[at..pair[1]];
            jobs.push(std::thread::Builder::new().spawn_scoped(scope, move || parse(slice, at, by, false, false))?);
        }
        jobs.into_iter()
            .map(|j| {
                j.join()
                    .map_err(|_| FfError::invalid("The file could not be read. Try a smaller table."))?
            })
            .collect::<Result<Vec<_>>>()
    })?;
    store.bytes = text;
    let row_count = chunks.iter().map(|c| c.rows.len()).sum::<usize>();
    let span_count = chunks.iter().map(|c| c.spans.len()).sum::<usize>();
    if row_count > MAX_ROWS + 1 || span_count > MAX_SPANS {
        return Err(limit());
    }
    let mut first = chunks.remove(0);
    first
        .rows
        .try_reserve_exact(row_count - first.rows.len())
        .map_err(|_| limit())?;
    first
        .spans
        .try_reserve_exact(span_count - first.spans.len())
        .map_err(|_| limit())?;
    for chunk in chunks {
        let offset = first.spans.len();
        first
            .escaped
            .extend(chunk.escaped.into_iter().map(|(i, s)| (offset + i, s)));
        first.spans.extend(chunk.spans);
        first.rows.extend(chunk.rows.into_iter().map(|r| Row {
            start: r.start + offset as u32,
            source: r.source + first.lines,
        }));
        first.lines += chunk.lines;
        first.unclosed |= chunk.unclosed;
    }
    for (i, s) in first.escaped {
        first.spans[i] = Span::new(store.bytes.len(), s.len(), TEXT)?;
        store.bytes.push_str(&s);
    }
    if first.unclosed {
        store
            .summary
            .notices
            .push("A quoted field has no closing quote. Check the final row.".into())
    }
    let mut ragged = false;
    let mut guessed = None;
    for (n, row) in first.rows.iter().enumerate() {
        let width = first
            .rows
            .get(n + 1)
            .map_or(first.spans.len(), |next| next.start as usize)
            - row.start as usize;
        if width > 1 && n < 20 {
            guessed.get_or_insert(n);
        }
        ragged |= n > 0 && width != store.columns;
        store.columns = store.columns.max(width);
    }
    if ragged {
        store
            .summary
            .notices
            .push("Some rows have fewer cells. Check the separator.".into())
    }
    store.heading = guessed.unwrap_or(0);
    store.rows = first.rows;
    store.spans = first.spans;
    Ok(store)
}

fn boundaries(b: &[u8], sep: u8) -> Vec<usize> {
    let threads = (b.len() / (1 << 20))
        .clamp(1, 32)
        .min(std::thread::available_parallelism().map_or(1, usize::from));
    let mut cuts = vec![0];
    if threads > 1 {
        let step = b.len() / threads;
        if !b.contains(&b'"') {
            for n in 1..threads {
                let at = n * step;
                if let Some(i) = b[at..].iter().position(|v| *v == b'\n') {
                    let end = at + i + 1;
                    if end < b.len() && cuts.last() != Some(&end) {
                        cuts.push(end)
                    }
                } else {
                    break;
                }
            }
        } else {
            let mut quoted = false;
            let mut field = true;
            let mut i = 0;
            while i < b.len() && cuts.len() < threads {
                let v = b[i];
                if v == b'"' && quoted {
                    if b.get(i + 1) == Some(&b'"') {
                        i += 1
                    } else {
                        quoted = false
                    }
                } else if !quoted {
                    if v == b'"' && field {
                        quoted = true
                    }
                    field = v == sep || matches!(v, b'\r' | b'\n');
                    if v == b'\n' && i >= cuts.len() * step && i + 1 < b.len() {
                        cuts.push(i + 1)
                    }
                }
                i += 1;
            }
        }
    }
    cuts.push(b.len());
    cuts
}

#[derive(Default)]
struct Part {
    rows: Vec<Row>,
    spans: Vec<Span>,
    escaped: Vec<(usize, String)>,
    lines: u32,
    unclosed: bool,
}
fn parse(text: &str, offset: usize, sep: u8, preview: bool, partial: bool) -> Result<Part> {
    let b = text.as_bytes();
    let mut out = Part::default();
    let mut i = 0;
    while i < b.len() {
        if matches!(b[i], b'\r' | b'\n') {
            i += 1 + usize::from(b[i] == b'\r' && b.get(i + 1) == Some(&b'\n'));
            out.lines += 1;
            continue;
        }
        if preview && out.rows.len() == PREVIEW {
            break;
        }
        if out.rows.len() > MAX_ROWS || out.spans.len() > MAX_SPANS {
            return Err(limit());
        }
        let start = out.spans.len();
        let source = out.lines + 1;
        loop {
            if out.spans.len() - start >= MAX_COLUMNS {
                return Err(limit());
            }
            if b.get(i) == Some(&b'"') {
                i += 1;
                let from = i;
                let mut escaped = false;
                while i < b.len() {
                    let c = b[i];
                    if c == b'"' {
                        if b.get(i + 1) != Some(&b'"') {
                            break;
                        }
                        escaped = true;
                        i += 1;
                    } else if c == b'\n' || c == b'\r' && b.get(i + 1) != Some(&b'\n') {
                        out.lines += 1
                    }
                    i += 1;
                }
                let close = i;
                if i == b.len() {
                    out.unclosed = true
                } else {
                    i += 1
                }
                // Text after the closing quote belongs to the field, as in Excel: "5" tall.
                let rest = i;
                while i < b.len() && b[i] != sep && !matches!(b[i], b'\n' | b'\r') {
                    i += 1
                }
                if escaped || i > rest {
                    if i - from > 2 * MAX_CELL {
                        return Err(limit());
                    }
                    let field = text[from..close].replace("\"\"", "\"") + &text[rest..i];
                    out.escaped.push((out.spans.len(), field));
                    out.spans.push(Span::default());
                } else {
                    out.spans.push(Span::new(offset + from, close - from, TEXT)?)
                }
            } else {
                let from = i;
                while i < b.len() && b[i] != sep && !matches!(b[i], b'\n' | b'\r') {
                    i += 1
                }
                out.spans.push(Span::new(offset + from, i - from, TEXT)?);
            }
            if b.get(i) == Some(&sep) {
                i += 1;
                continue;
            }
            if i == b.len() && partial {
                out.spans.truncate(start);
                out.escaped.retain(|(n, _)| *n < start);
                out.unclosed = false;
                if out.rows.is_empty() {
                    return Err(limit());
                }
                return Ok(out);
            }
            if i < b.len() {
                i += 1 + usize::from(b[i] == b'\r' && b.get(i + 1) == Some(&b'\n'));
                out.lines += 1;
            }
            out.rows.push(Row {
                start: start as u32,
                source,
            });
            break;
        }
    }
    Ok(out)
}
