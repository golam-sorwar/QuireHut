//! Formulas that Excel writes once for a filled range. Every other cell of the range only points to the first one.
use super::*;

/// A formula as it stands in a cell further down or to the right. Nothing when a reference would leave the sheet.
pub(crate) fn carried(text: &str, down: isize, right: isize) -> Option<String> {
    let bytes = text.as_bytes();
    let part = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'$' | b'_' | b'.' | b'\\' | b'?') || !b.is_ascii();
    let mut out = String::with_capacity(text.len() + 8);
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        match bytes[i] {
            quote @ (b'"' | b'\'') => {
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                i = (i + 1).min(bytes.len());
                // A quoted sheet is followed by its cells. A doubled quote opens the next part at once.
                out.push_str(&text[start..i]);
            }
            b'[' => {
                let mut depth = 0;
                while i < bytes.len() {
                    depth += i32::from(bytes[i] == b'[') - i32::from(bytes[i] == b']');
                    i += 1;
                    if depth == 0 {
                        break;
                    }
                }
                out.push_str(&text[start..i]);
            }
            b if part(b) => {
                while i < bytes.len() && part(bytes[i]) {
                    i += 1;
                }
                let word = &text[start..i];
                let next = bytes.get(i);
                // The name of a function, of a sheet or of a table.
                if matches!(next, Some(b'(' | b'!' | b'[')) {
                    out.push_str(word);
                    continue;
                }
                let ranged = next == Some(&b':') || start > 0 && bytes[start - 1] == b':';
                match place(word) {
                    Some((column, row)) if column.is_some() && row.is_some() || ranged => {
                        if let Some((fixed, n)) = column {
                            let n = if fixed { n } else { n.checked_add_signed(right)? };
                            if n == 0 || n > 16_384 {
                                return None;
                            }
                            out.push_str(if fixed { "$" } else { "" });
                            out.push_str(&crate::ooxml::column(n - 1));
                        }
                        if let Some((fixed, n)) = row {
                            let n = if fixed { n } else { n.checked_add_signed(down)? };
                            if n == 0 || n > 1_048_576 {
                                return None;
                            }
                            out.push_str(if fixed { "$" } else { "" });
                            out.push_str(&n.to_string());
                        }
                    }
                    _ => out.push_str(word),
                }
            }
            _ => {
                i += 1;
                out.push_str(&text[start..i]);
            }
        }
    }
    Some(out)
}
type Side = Option<(bool, usize)>;
/// The column and the row of `$A$1`, `$A` or `1`, each with whether it stays.
fn place(word: &str) -> Option<(Side, Side)> {
    let (fixed, rest) = word.strip_prefix('$').map_or((false, word), |r| (true, r));
    let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
    let (name, tail) = rest.split_at(letters);
    if name.is_empty() {
        return Some((None, Some((fixed, row(tail)?))));
    }
    let column = crate::builtin::xlsx::cell_at(&format!("{name}1"))
        .filter(|_| letters <= 3)?
        .1
        + 1;
    if tail.is_empty() {
        return Some((Some((fixed, column)), None));
    }
    let (still, digits) = tail.strip_prefix('$').map_or((false, tail), |r| (true, r));
    Some((Some((fixed, column)), Some((still, row(digits)?))))
}
fn row(digits: &str) -> Option<usize> {
    let plain = !digits.starts_with('0') && digits.bytes().all(|b| b.is_ascii_digit());
    digits.parse().ok().filter(|n| plain && (1..=1_048_576).contains(n))
}
/// How long all carried formulas of a sheet may be together.
const CARRIED: usize = 16 << 20;
/// The formulas of a sheet whose cells share one, by their cells. One that can't be told is left out, and so is one that
/// is longer than `most` and not written at its own cell. A small file can name a long one in very many cells.
/// The last part says whether all were carried.
pub(super) fn listed(root: El, most: usize) -> Result<(HashMap<Coord, String>, bool)> {
    let (mut room, mut whole) = (CARRIED, true);
    let mut first = HashMap::<String, (Coord, String)>::new();
    let mut out = HashMap::new();
    let mut at = 0;
    for r in root.kids("sheetData").flat_map(|d| d.kids("row")) {
        at = row_number(r, at)?;
        let mut c = 0;
        for cell in r.kids("c") {
            c = column_number(cell, at, c)?;
            let Some(f) = cell.kid("f").filter(|f| f.at("t") == Some("shared")) else {
                continue;
            };
            let Some(id) = f.at("si") else { continue };
            let own = f.words();
            if !own.is_empty() {
                first.insert(id.to_owned(), ((at, c), own.clone()));
                out.insert((at, c), own);
            } else if let Some(((r, q), base)) = first.get(id) {
                let Some(left) = room.checked_sub(base.len()).filter(|_| base.len() <= most) else {
                    whole = false;
                    continue;
                };
                room = left;
                if let Some(text) = carried(base, at as isize - *r as isize, c as isize - *q as isize) {
                    out.insert((at, c), text);
                }
            }
        }
    }
    Ok((out, whole))
}
/// Gives every cell its own formula, so that rows and columns can come and go between them.
pub(super) fn apart(src: &str) -> Result<Option<String>> {
    if !src.contains("shared") {
        return Ok(None);
    }
    let doc = tree(src)?;
    let root = doc.root_element();
    let (formulas, whole) = listed(root, usize::MAX)?;
    if !whole {
        return Err(large());
    }
    if formulas.is_empty() {
        return Ok(None);
    }
    let mut changes = vec![];
    let mut at = 0;
    for r in root.kids("sheetData").flat_map(|d| d.kids("row")) {
        at = row_number(r, at)?;
        let mut c = 0;
        for cell in r.kids("c") {
            c = column_number(cell, at, c)?;
            if let (Some(f), Some(text)) = (cell.kid("f"), formulas.get(&(at, c))) {
                if f.at("t") == Some("shared") {
                    changes.push((f.range(), format!("<f>{}</f>", x(text))));
                }
            }
        }
    }
    Ok(Some(patch(src, changes)?))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_carried_formula_moves_its_cells_and_nothing_else() {
        for (text, wanted) in [
            ("A1*3+$A$1", "C3*3+$A$1"),
            ("SUM($A1:B$2)", "SUM($A3:D$2)"),
            ("SUM(A:B,2:3,$C:$C)", "SUM(C:D,4:5,$C:$C)"),
            (
                r#"IF(A1="A1",'My A1 sheet'!B2,Q1!C3)"#,
                r#"IF(C3="A1",'My A1 sheet'!D4,Q1!E5)"#,
            ),
            ("LOG10(A1)+Rate2+1.5E3+Sales[A1]", "LOG10(C3)+Rate2+1.5E3+Sales[A1]"),
            (r#""it's "&A1&"a""b""#, r#""it's "&C3&"a""b""#),
        ] {
            assert_eq!(carried(text, 2, 2).as_deref(), Some(wanted));
        }
        assert_eq!(carried("A1", -1, 0), None);
        assert_eq!(carried("XFD1", 0, 1), None);
    }
    #[test]
    fn a_long_formula_that_very_many_cells_share_is_not_written_out_for_each() {
        let first = format!("A1{}", "+1".repeat(4_000));
        let cells: String = (2..=4_000)
            .map(|r| format!(r#"<row r="{r}"><c r="B{r}"><f t="shared" si="0"/></c></row>"#))
            .collect();
        let sheet = format!(
            r#"<worksheet xmlns="{NS}"><sheetData><row r="1"><c r="B1"><f t="shared" si="0" ref="B1:B4000">{first}</f></c></row>{cells}</sheetData></worksheet>"#
        );
        let doc = tree(&sheet).unwrap();
        let (found, whole) = listed(doc.root_element(), 1024).unwrap();
        assert_eq!((found.len(), whole), (1, false));
        let (found, whole) = listed(doc.root_element(), usize::MAX).unwrap();
        assert!(!whole && found.values().map(String::len).sum::<usize>() < 20 << 20);
        // Rows can't move among cells whose formulas are not all known.
        assert!(apart(&sheet).is_err());
    }
}
