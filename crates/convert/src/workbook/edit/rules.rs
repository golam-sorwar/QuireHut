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
    let rgb = fill
        .strip_prefix('#')
        .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(invalid)?
        .to_ascii_uppercase();
    let d = tree(src)?;
    let root = d.root_element();
    let item = format!(r#"<dxf><fill><patternFill><bgColor rgb="FF{rgb}"/></patternFill></fill></dxf>"#);
    if let Some(list) = root.kid("dxfs") {
        let count = list.kids("dxf").count();
        if count >= 65535 {
            return Err(large());
        }
        let wrapped = append_to(src, list, &item, &[("count", Some((count + 1).to_string()))])?;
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
pub(super) fn colour(src: &str, target: &str, kind: &str, value: &str, style: usize) -> Result<String> {
    let doc = tree(src)?;
    let root = doc.root_element();
    let priority = root
        .kids("conditionalFormatting")
        .flat_map(|f| f.kids("cfRule"))
        .filter_map(|r| r.at("priority")?.parse::<u32>().ok())
        .max()
        .unwrap_or_default()
        .checked_add(1)
        .ok_or_else(large)?;
    let (definition, formula) = match kind {
        "less" | "greater" => {
            let op = if kind == "less" { "lessThan" } else { "greaterThan" };
            (
                format!(r#"type="cellIs" operator="{op}""#),
                formula::number(value)?.to_string(),
            )
        }
        "contains"
            if !value.is_empty() && value.encode_utf16().count() <= 255 && !value.chars().any(char::is_control) =>
        {
            let start = target.split_once(':').ok_or_else(invalid)?.0;
            let term = value
                .replace('~', "~~")
                .replace('*', "~*")
                .replace('?', "~?")
                .replace('"', "\"\"");
            (
                format!(r#"type="containsText" operator="containsText" text="{}""#, x(value)),
                format!(r#"NOT(ISERROR(SEARCH("{}",{start})))"#, x(&term)),
            )
        }
        _ => return Err(invalid()),
    };
    let item = format!(
        r#"<conditionalFormatting sqref="{target}"><cfRule {definition} dxfId="{style}" priority="{priority}"><formula>{formula}</formula></cfRule></conditionalFormatting>"#
    );
    let at = position(root)?;
    patch(src, vec![(at..at, item)])
}
