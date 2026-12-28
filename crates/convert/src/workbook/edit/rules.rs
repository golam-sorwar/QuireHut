//! Inline data validation and differential formats. User input is limited
//! to literal text or a checked decimal, never arbitrary rule expressions.
use super::*;

pub(super) fn range(start: Coord, end: Coord) -> Result<String> {
    if start.0 == 0 || start.1 == 0 || end.0 > 1_048_576 || end.1 > 16384 || start.0 > end.0 || start.1 > end.1 {
        return Err(invalid());
    }
    Ok(format!("{}:{}", address(start), address(end)))
}
fn position(root: El) -> Result<usize> {
    root.children()
        .filter(|n| {
            n.is_element()
                && matches!(
                    n.tag_name().name(),
                    "sheetData"
                        | "sheetCalcPr"
                        | "sheetProtection"
                        | "protectedRanges"
                        | "scenarios"
                        | "autoFilter"
                        | "sortState"
                        | "dataConsolidate"
                        | "customSheetViews"
                        | "mergeCells"
                        | "phoneticPr"
                        | "conditionalFormatting"
                )
        })
        .map(|n| n.range().end)
        .next_back()
        .ok_or_else(unsupported)
}
pub(super) fn dropdown(src: &str, target: &str, values: &[String]) -> Result<String> {
    let d = tree(src)?;
    let root = d.root_element();
    let joined = values.join(",");
    if values.is_empty()
        || joined.encode_utf16().count() > 255
        || values
            .iter()
            .any(|v| v.trim().is_empty() || v.contains([',', '"']) || v.chars().any(char::is_control))
    {
        return Err(FfError::invalid(
            "Use a list of up to 255 characters. Remove commas, line breaks and double quotes from each choice.",
        ));
    }
    let item = format!(
        r#"<dataValidation type="list" allowBlank="1" showErrorMessage="1" sqref="{target}"><formula1>"{}"</formula1></dataValidation>"#,
        x(&joined)
    );
    let hole = crate::builtin::xlsx::area(target).ok_or_else(invalid)?;
    if !newer(src, root, hole, false, true)?.is_empty() {
        return Err(FfError::invalid("This range already has a validation rule."));
    }
    if let Some(list) = root.kid("dataValidations") {
        let mut count = 1;
        let [a, b, c, e] = crate::builtin::xlsx::area(target).ok_or_else(invalid)?;
        for rule in list.kids("dataValidation") {
            for part in rule.at("sqref").ok_or_else(unsupported)?.split_ascii_whitespace() {
                let [r, k, s, l] = crate::builtin::xlsx::area(part).ok_or_else(unsupported)?;
                if r <= c && k <= e && s >= a && l >= b {
                    return Err(FfError::invalid("This range already has a validation rule."));
                }
            }
            count += 1;
        }
        let wrapped = append_to(src, list, &item, &[("count", Some(count.to_string()))])?;
        patch(src, vec![(list.range(), wrapped)])
    } else {
        let at = position(root)?;
        patch(
            src,
            vec![(
                at..at,
                format!(r#"<dataValidations count="1">{item}</dataValidations>"#),
            )],
        )
    }
}
pub(super) fn differential(src: &str, fill: &str) -> Result<(String, usize)> {
    look(src, &format!("<dxf>{}</dxf>", behind(fill)?))
}
/// The look of an earlier rule with another colour behind the letters, or without one. There is none when nothing is
/// left of it.
pub(super) fn recoloured(src: &str, old: usize, fill: &str) -> Result<Option<(String, usize)>> {
    let d = tree(src)?;
    let list = d.root_element().kid("dxfs");
    let Some(old) = list.and_then(|l| l.kids("dxf").nth(old)) else {
        return Ok(None);
    };
    let new = if fill.is_empty() { String::new() } else { behind(fill)? };
    let kept: Vec<El> = old.children().filter(|n| n.is_element() && !n.is("fill")).collect();
    if kept.is_empty() {
        return Ok(None);
    }
    // The parts of a look have a fixed order.
    let (front, back): (Vec<El>, Vec<El>) = kept.into_iter().partition(|n| n.is("font") || n.is("numFmt"));
    let text = |list: Vec<El>| list.into_iter().map(|n| &src[n.range()]).collect::<String>();
    look(src, &format!("<dxf>{}{new}{}</dxf>", text(front), text(back))).map(Some)
}
fn behind(fill: &str) -> Result<String> {
    let rgb = hex(fill)?;
    Ok(format!(
        r#"<fill><patternFill><bgColor rgb="FF{rgb}"/></patternFill></fill>"#
    ))
}
fn look(src: &str, item: &str) -> Result<(String, usize)> {
    let d = tree(src)?;
    let root = d.root_element();
    if let Some(list) = root.kid("dxfs") {
        let count = list.kids("dxf").count();
        if count >= 65535 {
            return Err(large());
        }
        let wrapped = append_to(src, list, item, &[("count", Some((count + 1).to_string()))])?;
        Ok((patch(src, vec![(list.range(), wrapped)])?, count))
    } else {
        let pos = root
            .children()
            .filter(|n| {
                n.is_element()
                    && matches!(
                        n.tag_name().name(),
                        "numFmts" | "fonts" | "fills" | "borders" | "cellStyleXfs" | "cellXfs" | "cellStyles"
                    )
            })
            .map(|n| n.range().end)
            .next_back()
            .ok_or_else(unsupported)?;
        Ok((
            patch(src, vec![(pos..pos, format!(r#"<dxfs count="1">{item}</dxfs>"#))])?,
            0,
        ))
    }
}
pub(super) fn colour(
    src: &str,
    target: &str,
    kind: &str,
    [value, other]: [&String; 2],
    style: usize,
) -> Result<String> {
    let doc = tree(src)?;
    let root = doc.root_element();
    // Stripes are a background. Every other rule stays above them.
    let under = kind == "stripes";
    let (mut changes, priority) = if under {
        (Vec::new(), last(root)?.checked_add(1).ok_or_else(large)?)
    } else {
        (make_room(root, 1)?, 1)
    };
    let start = target.split_once(':').ok_or_else(invalid)?.0;
    let bound = |v: &str| -> Result<String> { Ok(format!("<formula>{}</formula>", formula::number(v)?)) };
    let (definition, formulas) = match kind {
        "less" => (r#"type="cellIs" operator="lessThan""#.into(), bound(value)?),
        "greater" => (r#"type="cellIs" operator="greaterThan""#.into(), bound(value)?),
        "equal" => (r#"type="cellIs" operator="equal""#.into(), bound(value)?),
        "between" => (
            r#"type="cellIs" operator="between""#.into(),
            bound(value)? + &bound(other)?,
        ),
        "duplicate" => (r#"type="duplicateValues""#.into(), String::new()),
        "top" | "bottom" => {
            let n: u32 = value.trim().parse().map_err(|_| invalid())?;
            if !(1..=1000).contains(&n) {
                return Err(FfError::invalid("Choose a number from 1 to 1,000."));
            }
            let low = if kind == "bottom" { r#" bottom="1""# } else { "" };
            (format!(r#"type="top10"{low} rank="{n}""#), String::new())
        }
        "above" => (r#"type="aboveAverage""#.into(), String::new()),
        "below" => (r#"type="aboveAverage" aboveAverage="0""#.into(), String::new()),
        "stripes" => {
            // The second row is the first with a colour. The rows keep taking turns when some are added or sorted.
            let row = crate::builtin::xlsx::cell_at(start).ok_or_else(invalid)?.0;
            (
                r#"type="expression""#.into(),
                format!("<formula>MOD(ROW(),2)={}</formula>", row % 2),
            )
        }
        "contains"
            if !value.is_empty() && value.encode_utf16().count() <= 255 && !value.chars().any(char::is_control) =>
        {
            let term = value
                .replace('~', "~~")
                .replace('*', "~*")
                .replace('?', "~?")
                .replace('"', "\"\"");
            (
                format!(r#"type="containsText" operator="containsText" text="{}""#, x(value)),
                format!(r#"<formula>NOT(ISERROR(SEARCH("{}",{start})))</formula>"#, x(&term)),
            )
        }
        _ => return Err(invalid()),
    };
    let item = format!(
        r#"<conditionalFormatting sqref="{target}"><cfRule {definition} dxfId="{style}" priority="{priority}">{formulas}</cfRule></conditionalFormatting>"#
    );
    let at = position(root)?;
    changes.push((at..at, item));
    patch(src, changes)
}
/// Colours that depend on how large a value is: from the smallest to the largest, or bars.
pub(super) enum Scale {
    Colours(Vec<String>),
    Bars(String),
}
fn hex(colour: &str) -> Result<String> {
    colour
        .strip_prefix('#')
        .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_uppercase)
        .ok_or_else(invalid)
}
pub(super) fn scale(kind: &str, fill: &str, colours: &[String]) -> Result<Option<Scale>> {
    Ok(match kind {
        "scale" if (2..=3).contains(&colours.len()) => {
            Some(Scale::Colours(colours.iter().map(|c| hex(c)).collect::<Result<_>>()?))
        }
        "scale" => return Err(invalid()),
        "bars" => Some(Scale::Bars(hex(fill)?)),
        _ => None,
    })
}
/// Where the order of each rule is written. Newer versions of Excel add rules in a place of their own, and those count
/// in the same order.
fn orders(root: El) -> Result<Vec<(std::ops::Range<usize>, i32)>> {
    let newer = root.kids("extLst").flat_map(|e| e.descendants());
    let rules = root.kids("conditionalFormatting").flat_map(|f| f.kids("cfRule"));
    rules
        .chain(newer.filter(|n| n.is("cfRule")))
        .filter_map(|rule| rule.attribute_node("priority"))
        .map(|old| Ok((old.range(), old.value().parse().map_err(|_| unsupported())?)))
        .collect()
}
fn last(root: El) -> Result<i32> {
    Ok(orders(root)?.into_iter().map(|(_, n)| n).max().unwrap_or(0).max(0))
}
/// The newest rule comes first, as in Excel. Otherwise an older one could hide what was just added.
fn make_room(root: El, by: i32) -> Result<Vec<(std::ops::Range<usize>, String)>> {
    orders(root)?
        .into_iter()
        .map(|(at, n)| Ok((at, format!(r#"priority="{}""#, n.checked_add(by).ok_or_else(large)?))))
        .collect()
}
pub(super) fn graded(src: &str, target: &str, scale: &Scale) -> Result<String> {
    let doc = tree(src)?;
    let root = doc.root_element();
    let mut changes = make_room(root, 1)?;
    let edge = |kind: &str| format!(r#"<cfvo type="{kind}"/>"#);
    let rgb = |c: &String| format!(r#"<color rgb="FF{c}"/>"#);
    let (kind, body) = match scale {
        Scale::Colours(list) => {
            let middle = if list.len() == 3 {
                r#"<cfvo type="percentile" val="50"/>"#
            } else {
                ""
            };
            let colours: String = list.iter().map(rgb).collect();
            let body = format!(
                "<colorScale>{}{middle}{}{colours}</colorScale>",
                edge("min"),
                edge("max")
            );
            ("colorScale", body)
        }
        Scale::Bars(colour) => {
            let body = format!("<dataBar>{}{}{}</dataBar>", edge("min"), edge("max"), rgb(colour));
            ("dataBar", body)
        }
    };
    let item = format!(
        r#"<conditionalFormatting sqref="{target}"><cfRule type="{kind}" priority="1">{body}</cfRule></conditionalFormatting>"#
    );
    let at = position(root)?;
    changes.push((at..at, item));
    patch(src, changes)
}

/// Gives each word of a list its own colour. The words come with the number of their look.
pub(super) fn coloured(src: &str, target: &str, words: &[(&str, usize)]) -> Result<String> {
    if words.is_empty() {
        return Ok(src.to_owned());
    }
    let doc = tree(src)?;
    let root = doc.root_element();
    let mut changes = make_room(root, i32::try_from(words.len()).map_err(|_| large())?)?;
    let mut rules = String::new();
    for (i, (word, style)) in words.iter().enumerate() {
        // A number that is chosen from a list is kept as a number.
        let value = match word.parse::<f64>() {
            Ok(n) if n.is_finite() => n.to_string(),
            _ => format!("\"{word}\""),
        };
        rules.push_str(&format!(
            r#"<cfRule type="cellIs" operator="equal" dxfId="{style}" priority="{}"><formula>{}</formula></cfRule>"#,
            i + 1,
            x(&value)
        ));
    }
    let at = position(root)?;
    let item = format!(r#"<conditionalFormatting sqref="{target}">{rules}</conditionalFormatting>"#);
    changes.push((at..at, item));
    patch(src, changes)
}
/// The numbers of the looks that words had, before their rules went.
pub(super) type Looks = HashMap<String, usize>;
/// Takes the colours away that the words of a list have in exactly these cells. Every other rule stays.
pub(super) fn plain_words(src: &str, target: &str) -> Result<(String, Looks)> {
    let doc = tree(src)?;
    let root = doc.root_element();
    let hole = crate::builtin::xlsx::area(target);
    let here = |n: &El| hole.is_some() && n.at("sqref").and_then(crate::builtin::xlsx::area) == hole;
    let lists = root.kids("dataValidations").flat_map(|l| l.kids("dataValidation"));
    let text = lists.filter(here).find_map(|c| c.kid("formula1")).map(|f| f.words());
    let Some(words) = text.as_deref().and_then(crate::workbook::aside::listed_words) else {
        return Ok((src.to_owned(), Looks::new()));
    };
    let of_list = |rule: El| crate::workbook::aside::word_of(rule).is_some_and(|w| words.contains(&w));
    let groups = root.kids("conditionalFormatting").filter(here);
    let gone: Vec<El> = groups.filter(|g| g.kids("cfRule").all(of_list)).collect();
    let mut rules: Vec<El> = gone.iter().flat_map(|g| g.kids("cfRule")).collect();
    rules.sort_by_key(|r| r.whole("priority"));
    let mut looks = Looks::new();
    for rule in rules {
        let look = rule.whole("dxfId").and_then(|i| usize::try_from(i).ok());
        if let Some((word, look)) = crate::workbook::aside::word_of(rule).zip(look) {
            looks.entry(word).or_insert(look);
        }
    }
    let gone = gone.into_iter().map(|g| (g.range(), String::new()));
    Ok((patch(src, gone.collect())?, looks))
}

/// What may be typed into cells. Dates come as year, month and day.
pub(super) struct Check<'a> {
    pub kind: &'a str,
    pub how: &'a str,
    pub from: &'a str,
    pub to: &'a str,
    pub title: &'a str,
    pub message: &'a str,
}
pub(super) fn checked(src: &str, target: &str, check: &Check, late: bool) -> Result<String> {
    let wrong = || FfError::invalid("Check the values of this rule.");
    let bound = |text: &str| -> Result<String> {
        let n = match check.kind {
            "date" => crate::builtin::xlsx::iso(text, late).ok_or_else(wrong)?,
            _ => text.trim().parse::<f64>().map_err(|_| wrong())?,
        };
        let whole = matches!(check.kind, "whole" | "textLength");
        if !n.is_finite() || whole && n.fract() != 0. || check.kind == "textLength" && n < 0. {
            return Err(wrong());
        }
        Ok(n.to_string())
    };
    let mut attrs = String::new();
    let body = match check.kind {
        "words" => {
            let words: Vec<&str> = check.from.lines().map(str::trim).filter(|w| !w.is_empty()).collect();
            let joined = words.join(",");
            if words.is_empty() || words.iter().any(|w| w.contains([',', '"'])) || joined.encode_utf16().count() > 255 {
                return Err(FfError::invalid(
                    "Use up to 255 characters for the list, without commas and quotation marks.",
                ));
            }
            format!("<formula1>\"{}\"</formula1>", x(&joined))
        }
        "list" if check.from.contains('!') => {
            return Err(FfError::invalid(
                "The values have to be on this sheet. Copy them here, or type them as a list.",
            ));
        }
        "list" => {
            let cells = check.from.replace('$', "");
            let [a, b, c, d] = crate::builtin::xlsx::area(&cells).ok_or_else(wrong)?;
            range((a + 1, b + 1), (c + 1, d + 1))?;
            format!(
                "<formula1>{}:{}</formula1>",
                page::fixed((a + 1, b + 1)),
                page::fixed((c + 1, d + 1))
            )
        }
        "whole" | "decimal" | "date" | "textLength" => {
            let two = matches!(check.how, "between" | "notBetween");
            let one = matches!(
                check.how,
                "equal" | "notEqual" | "greaterThan" | "lessThan" | "greaterThanOrEqual" | "lessThanOrEqual"
            );
            if !two && !one {
                return Err(wrong());
            }
            attrs = format!(r#" operator="{}""#, check.how);
            let a = bound(check.from)?;
            if two {
                let b = bound(check.to)?;
                if a.parse::<f64>().ok() > b.parse::<f64>().ok() {
                    return Err(FfError::invalid("The first value has to be the smaller one."));
                }
                format!("<formula1>{a}</formula1><formula2>{b}</formula2>")
            } else {
                format!("<formula1>{a}</formula1>")
            }
        }
        _ => return Err(wrong()),
    };
    // Excel refuses a file with longer texts.
    for (text, most) in [(check.title, 32), (check.message, 225)] {
        if text.encode_utf16().count() > most || text.chars().any(char::is_control) {
            return Err(FfError::invalid(format!(
                "Use up to {most} characters for this message."
            )));
        }
    }
    for (key, text) in [("errorTitle", check.title), ("error", check.message)] {
        if !text.trim().is_empty() {
            attrs.push_str(&format!(r#" {key}="{}""#, x(text.trim())));
        }
    }
    let kind = if check.kind == "words" { "list" } else { check.kind };
    let item = format!(
        r#"<dataValidation type="{kind}"{attrs} allowBlank="1" showErrorMessage="1" sqref="{target}">{body}</dataValidation>"#
    );
    let doc = tree(src)?;
    let root = doc.root_element();
    if let Some(list) = root.kid("dataValidations") {
        let count = (list.kids("dataValidation").count() + 1).to_string();
        let next = append_to(src, list, &item, &[("count", Some(count))])?;
        return patch(src, vec![(list.range(), next)]);
    }
    attach::place(
        src,
        root,
        "dataValidations",
        format!(r#"<dataValidations count="1">{item}</dataValidations>"#),
    )
}
/// The parts of an area that lie outside another one.
fn cut(area: [usize; 4], hole: [usize; 4]) -> Vec<[usize; 4]> {
    let [a, b, c, d] = area;
    let [e, f, g, h] = hole;
    if e > c || g < a || f > d || h < b {
        return vec![area];
    }
    let (top, end) = (a.max(e), c.min(g));
    let mut out = vec![];
    if a < e {
        out.push([a, b, e - 1, d]);
    }
    if c > g {
        out.push([g + 1, b, c, d]);
    }
    if b < f {
        out.push([top, b, end, f - 1]);
    }
    if d > h {
        out.push([top, h + 1, end, d]);
    }
    out
}
/// Whether a condition reads the same from every cell: a number, a text, a name or cells that do not move along.
fn still(formula: &str) -> bool {
    // These two say where they stand themselves.
    let own = ["ROW(", "COLUMN("]
        .iter()
        .any(|f| formula.to_ascii_uppercase().contains(f));
    !own && structure::along(formula, 1, 1, false).is_ok_and(|f| f == formula)
}
/// What an item with these cells says after a part of them is taken out. Nothing means that the item goes.
fn rest(list: &str, hole: [usize; 4], formulas: &[El]) -> Result<Option<String>> {
    let mut left = vec![];
    for area in list.split_ascii_whitespace() {
        let area = crate::builtin::xlsx::area(area).ok_or_else(unsupported)?;
        left.extend(cut(area, hole));
    }
    let name = |[a, b, c, d]: [usize; 4]| {
        let (first, last) = (address((a + 1, b + 1)), address((c + 1, d + 1)));
        if first == last {
            first
        } else {
            format!("{first}:{last}")
        }
    };
    let next = left.into_iter().map(name).collect::<Vec<_>>().join(" ");
    let corner = |s: &str| s.split([' ', ':']).next().map(str::to_owned);
    if !next.is_empty() && corner(&next) != corner(list) && !formulas.iter().all(|f| still(&f.words())) {
        return Err(FfError::invalid(
            "This rule counts from its first cell. Select all of its cells to change it.",
        ));
    }
    Ok((!next.is_empty()).then_some(next))
}
type Changes = Vec<(std::ops::Range<usize>, String)>;
/// The same for what newer versions of Excel write at the end of a sheet, such as bars with an axis and lists from
/// another sheet. Without this a rule would come back in Excel after it was taken away here.
fn newer(src: &str, root: El, hole: [usize; 4], colours: bool, checks: bool) -> Result<Changes> {
    let mut changes = vec![];
    let Some(all) = root.kid("extLst") else {
        return Ok(changes);
    };
    let elements = |n: El<'_, '_>| n.children().filter(|c| c.is_element()).count();
    let mut gone = 0;
    for ext in all.kids("ext") {
        let mut own = vec![];
        let (mut items, mut out) = (0, 0);
        for list in ext.children().filter(|n| n.is_element()) {
            let item = match list.tag_name().name() {
                "conditionalFormattings" if colours => "conditionalFormatting",
                "dataValidations" if checks => "dataValidation",
                _ => {
                    items += 1;
                    continue;
                }
            };
            let before = out;
            for n in list.children().filter(|n| n.is_element()) {
                items += 1;
                let cells = n.kid("sqref").filter(|_| n.is(item)).ok_or_else(unsupported)?;
                let formulas: Vec<El> = n.descendants().filter(|f| f.is("f")).collect();
                let list = cells.words();
                match rest(&list, hole, &formulas)? {
                    Some(next) if touches(&list, hole) => {
                        own.push((rename::text_range(src, cells)?, next));
                    }
                    Some(_) => {}
                    None => {
                        out += 1;
                        own.push((n.range(), String::new()));
                    }
                }
            }
            if let Some(count) = list.attribute_node("count").filter(|_| out > before) {
                let left = elements(list) - (out - before);
                own.push((count.range(), format!(r#"count="{left}""#)));
            }
        }
        if out > 0 && out == items {
            gone += 1;
            changes.push((ext.range(), String::new()));
        } else {
            changes.extend(own);
        }
    }
    if gone > 0 && gone == elements(all) {
        return Ok(vec![(all.range(), String::new())]);
    }
    Ok(changes)
}
fn touches(list: &str, [e, f, g, h]: [usize; 4]) -> bool {
    let mut areas = list.split_ascii_whitespace().filter_map(crate::builtin::xlsx::area);
    areas.any(|[a, b, c, d]| e <= c && g >= a && f <= d && h >= b)
}
/// The sheet without the colour rules or the checks of these cells.
pub(super) fn without(src: &str, target: &str, colours: bool, checks: bool) -> Result<String> {
    let hole = crate::builtin::xlsx::area(target).ok_or_else(invalid)?;
    let doc = tree(src)?;
    let root = doc.root_element();
    let mut changes = newer(src, root, hole, colours, checks)?;
    // What lies elsewhere is not written again.
    let over = |item: &El| touches(item.at("sqref").unwrap_or(""), hole);
    let rest = |item: El, formulas: &[El]| rest(item.at("sqref").ok_or_else(unsupported)?, hole, formulas);
    let list = root.kid("dataValidations").filter(|_| checks);
    if let Some(list) = list.filter(|l| l.kids("dataValidation").any(|i| over(&i))) {
        let mut count = 0;
        let mut body = String::new();
        for item in list.kids("dataValidation") {
            if !over(&item) {
                count += 1;
                body.push_str(&src[item.range()]);
                continue;
            }
            let formulas: Vec<El> = item.kids("formula1").chain(item.kids("formula2")).collect();
            if let Some(next) = rest(item, &formulas)? {
                count += 1;
                body.push_str(&append_to(src, item, "", &[("sqref", Some(next))])?);
            }
        }
        let next = if count == 0 {
            String::new()
        } else {
            let open = opening(src, list, &[("count", Some(count.to_string()))])?;
            format!("{open}{body}</dataValidations>")
        };
        changes.push((list.range(), next));
    }
    if colours {
        for group in root.kids("conditionalFormatting").filter(over) {
            let formulas: Vec<El> = group.kids("cfRule").flat_map(|r| r.kids("formula")).collect();
            let next = match rest(group, &formulas)? {
                Some(next) => append_to(src, group, "", &[("sqref", Some(next))])?,
                None => String::new(),
            };
            changes.push((group.range(), next));
        }
    }
    patch(src, changes)
}
