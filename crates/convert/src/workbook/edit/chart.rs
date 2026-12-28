//! New editable Excel charts with numeric data and literal labels.
use super::*;
use crate::ooxml::{rels, types, HEAD, REL};
const SHEET: &str = "xl/worksheets/sheet1.xml";
const DRAWING: &str = "xl/drawings/drawing1.xml";
const CHART: &str = "xl/charts/chart1.xml";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const D: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Series {
    name: String,
    values: Vec<Option<f64>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Spec {
    kind: String,
    title: String,
    labels: Vec<String>,
    series: Vec<Series>,
    #[serde(default)]
    colours: Vec<String>,
    #[serde(default)]
    show_labels: bool,
}
fn bad() -> FfError {
    FfError::invalid("Choose a chart with matching labels and finite values. Scatter charts need numeric labels.")
}
fn point(i: usize, value: &str) -> String {
    format!(r#"<c:pt idx="{i}"><c:v>{value}</c:v></c:pt>"#)
}
fn source(col: &str, n: usize, number: bool, values: &str) -> String {
    let (kind, format) = if number {
        ("num", "<c:formatCode>General</c:formatCode>")
    } else {
        ("str", "")
    };
    let axis = format!("Data!${col}$2:${col}${}", n + 1);
    format!(
        r#"<c:{kind}Ref><c:f>{axis}</c:f><c:{kind}Cache>{format}<c:ptCount val="{n}"/>{values}</c:{kind}Cache></c:{kind}Ref>"#
    )
}
fn axis(kind: &str, id: usize, other: usize, side: &str) -> String {
    format!(
        r#"<c:{kind}><c:axId val="{id}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{side}"/><c:tickLblPos val="nextTo"/><c:crossAx val="{other}"/><c:crosses val="autoZero"/></c:{kind}>"#
    )
}
fn drawing(col: usize) -> String {
    let corner = |c: usize, r: usize| {
        format!("<xdr:col>{c}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{r}</xdr:row><xdr:rowOff>0</xdr:rowOff>")
    };
    format!(
        r#"{HEAD}<xdr:wsDr xmlns:xdr="{D}" xmlns:a="{A}" xmlns:c="{C}" xmlns:r="{REL}"><xdr:twoCellAnchor editAs="oneCell"><xdr:from>{}</xdr:from><xdr:to>{}</xdr:to><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="1" name="Chart 1"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="{C}"><c:chart r:id="chart1"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>"#,
        corner(col, 1),
        corner(col + 10, 20)
    )
}
impl Spec {
    fn render(&self) -> Result<(String, String)> {
        let n = self.labels.len();
        let series = self.series.len();
        let valid = |text: &str| text.chars().count() <= 255 && !text.chars().any(char::is_control);
        if !(1..=1000).contains(&n)
            || !(1..=12).contains(&series)
            || !valid(&self.title)
            || self.labels.iter().any(|s| !valid(s))
            || self.series.iter().any(|s| {
                !valid(&s.name)
                    || s.values.len() != n
                    || s.values.iter().all(Option::is_none)
                    || s.values.iter().flatten().any(|v| !v.is_finite() || v.abs() >= 1e308)
            })
        {
            return Err(bad());
        }
        let mut colours = Vec::new();
        for raw in self.colours.iter().take(12) {
            let s = raw.trim_start_matches('#');
            if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(bad());
            }
            colours.push(s.to_ascii_uppercase());
        }
        let kind = self.kind.as_str();
        let scatter = kind == "Scatter";
        let pie = kind == "Pie";
        let (tag, config) = match kind {
            "Bar" => ("barChart", r#"<c:barDir val="bar"/><c:grouping val="clustered"/>"#),
            "Column" => ("barChart", r#"<c:barDir val="col"/><c:grouping val="clustered"/>"#),
            "Stacked" => ("barChart", r#"<c:barDir val="col"/><c:grouping val="stacked"/>"#),
            "Line" => ("lineChart", r#"<c:grouping val="standard"/>"#),
            "Area" => ("areaChart", r#"<c:grouping val="standard"/>"#),
            "Scatter" => ("scatterChart", r#"<c:scatterStyle val="marker"/>"#),
            "Pie"
                if series == 1
                    && self.series[0].values.iter().flatten().all(|n| *n >= 0.)
                    && self.series[0].values.iter().flatten().any(|n| *n > 0.) =>
            {
                ("pieChart", r#"<c:varyColors val="1"/>"#)
            }
            _ => return Err(bad()),
        };
        let mut sheet = format!(
            r#"{HEAD}<worksheet xmlns="{NS}" xmlns:r="{REL}"><dimension ref="A1:{}{}"/><cols><col min="1" max="1" width="24" customWidth="1"/><col min="2" max="{}" width="16" customWidth="1"/></cols><sheetData><row r="1"><c r="A1" t="inlineStr">{}</c>"#,
            column(series),
            n + 1,
            series + 1,
            inline("Category")?
        );
        for (i, s) in self.series.iter().enumerate() {
            sheet.push_str(&format!(
                r#"<c r="{}1" t="inlineStr">{}</c>"#,
                column(i + 1),
                inline(&s.name)?
            ));
        }
        sheet.push_str("</row>");
        let mut category = String::new();
        for (i, label) in self.labels.iter().enumerate() {
            let r = i + 2;
            sheet.push_str(&format!(r#"<row r="{r}">"#));
            if scatter {
                let value = label
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && v.abs() < 1e308)
                    .ok_or_else(bad)?;
                sheet.push_str(&format!(r#"<c r="A{r}"><v>{value}</v></c>"#));
                category.push_str(&point(i, &value.to_string()));
            } else {
                sheet.push_str(&format!(r#"<c r="A{r}" t="inlineStr">{}</c>"#, inline(label)?));
                category.push_str(&point(i, &x(label)));
            }
            for (j, s) in self.series.iter().enumerate() {
                if let Some(value) = s.values[i] {
                    sheet.push_str(&format!(r#"<c r="{}{r}"><v>{value}</v></c>"#, column(j + 1)));
                }
            }
            sheet.push_str("</row>");
        }
        sheet.push_str(r#"</sheetData><drawing r:id="drawing1"/></worksheet>"#);
        let mut xml = format!(
            r#"{HEAD}<c:chartSpace xmlns:c="{C}" xmlns:a="{A}"><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:plotArea><c:layout/><c:{tag}>{config}"#,
            x(&self.title)
        );
        for (i, s) in self.series.iter().enumerate() {
            let col = column(i + 1);
            let label = format!("Data!${col}$1");
            xml.push_str(&format!(r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx><c:strRef><c:f>{label}</c:f><c:strCache><c:ptCount val="1"/>{}</c:strCache></c:strRef></c:tx>"#,point(0,&x(&s.name))));
            if !colours.is_empty() {
                let fill = |idx: usize| {
                    format!(
                        r#"<a:solidFill><a:srgbClr val="{}"/></a:solidFill>"#,
                        colours[idx % colours.len()]
                    )
                };
                if pie {
                    for j in 0..n {
                        xml.push_str(&format!(
                            r#"<c:dPt><c:idx val="{j}"/><c:spPr>{}</c:spPr></c:dPt>"#,
                            fill(j)
                        ));
                    }
                } else if kind == "Line" {
                    xml.push_str(&format!("<c:spPr><a:ln>{}</a:ln></c:spPr>", fill(i)))
                } else if !scatter {
                    xml.push_str(&format!("<c:spPr>{}</c:spPr>", fill(i)))
                }
            }
            if scatter {
                xml.push_str(r#"<c:spPr><a:ln><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val="circle"/><c:size val="6"/></c:marker>"#)
            }
            let (xt, yt) = if scatter { ("xVal", "yVal") } else { ("cat", "val") };
            let mut points = String::new();
            for (j, v) in s.values.iter().enumerate() {
                if let Some(value) = v {
                    points.push_str(&point(j, &value.to_string()))
                }
            }
            xml.push_str(&format!(
                "<c:{xt}>{}</c:{xt}><c:{yt}>{}</c:{yt}></c:ser>",
                source("A", n, scatter, &category),
                source(&col, n, true, &points)
            ));
        }
        if self.show_labels {
            xml.push_str(r#"<c:dLbls><c:showVal val="1"/></c:dLbls>"#)
        }
        if kind == "Stacked" {
            xml.push_str(r#"<c:overlap val="100"/>"#)
        }
        if !pie {
            xml.push_str(r#"<c:axId val="1"/><c:axId val="2"/>"#)
        }
        xml.push_str(&format!("</c:{tag}>"));
        if !pie {
            xml.push_str(&axis(
                if scatter { "valAx" } else { "catAx" },
                1,
                2,
                if kind == "Bar" { "l" } else { "b" },
            ));
            xml.push_str(&axis("valAx", 2, 1, if kind == "Bar" { "b" } else { "l" }));
        }
        xml.push_str("</c:plotArea>");
        if series > 1 || pie {
            xml.push_str(r#"<c:legend><c:legendPos val="r"/><c:overlay val="0"/></c:legend>"#)
        }
        xml.push_str(r#"<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart></c:chartSpace>"#);
        Ok((sheet, xml))
    }
}
pub fn chart(params: &Value, out: &Path) -> Result<Value> {
    let spec: Spec = serde_json::from_value(params.clone()).map_err(|_| bad())?;
    let (worksheet, chart) = spec.render()?;
    let mut parts: Vec<(String, Vec<u8>)> = save::parts()
        .into_iter()
        .filter(|(k, _)| *k != "[Content_Types].xml")
        .map(|(k, s)| (k.into(), s.into_bytes()))
        .collect();
    let content = types(&[
        ("/xl/workbook.xml".into(), "spreadsheetml.sheet.main"),
        ("/xl/styles.xml".into(), "spreadsheetml.styles"),
        (format!("/{SHEET}"), "spreadsheetml.worksheet"),
        (format!("/{DRAWING}"), "drawing"),
        (format!("/{CHART}"), "drawingml.chart"),
    ]);
    for (name, xml) in [
        ("[Content_Types].xml", content),
        (SHEET, worksheet),
        (
            "xl/worksheets/_rels/sheet1.xml.rels",
            rels(&[("drawing1", "drawing", "../drawings/drawing1.xml")]),
        ),
        (DRAWING, drawing(spec.series.len() + 2)),
        (
            "xl/drawings/_rels/drawing1.xml.rels",
            rels(&[("chart1", "chart", "../charts/chart1.xml")]),
        ),
        (CHART, chart),
    ] {
        tree(&xml)?;
        parts.push((name.into(), xml.into_bytes()));
    }
    let bytes = package(&parts)?;
    std::fs::write(out, &bytes)?;
    let saved = std::fs::read(out)?;
    if bytes != saved {
        return Err(FfError::verify("The chart workbook did not match."));
    }
    let mut book = Book::open(&saved)?;
    if book
        .pack
        .rels(SHEET)
        .get("drawing1")
        .is_none_or(|r| r.target != DRAWING || r.outside)
        || book
            .pack
            .rels(DRAWING)
            .get("chart1")
            .is_none_or(|r| r.target != CHART || r.outside)
    {
        return Err(bad());
    }
    Ok(json!({"bytes":saved.len(),"categories":spec.labels.len()}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn six_chart_types_reference_real_numeric_cells_and_keep_titles_literal() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("Chart.xlsx");
        for (kind, element) in [
            ("Bar", "barChart"),
            ("Column", "barChart"),
            ("Pie", "pieChart"),
            ("Line", "lineChart"),
            ("Scatter", "scatterChart"),
            ("Area", "areaChart"),
        ] {
            let labels = if kind == "Scatter" {
                json!(["1", "2"])
            } else {
                json!(["=X()", "A & B"])
            };
            let params = json!({"kind":kind,"title":"Income < costs","labels":labels,"showLabels":true,"series":[{"name":"Budget","values":[5,7.5]}]});
            chart(&params, &path).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let mut book = Book::open(&bytes).unwrap();
            let sheet = read_text(&mut book, SHEET).unwrap();
            let chart = read_text(&mut book, CHART).unwrap();
            let d = tree(&chart).unwrap();
            assert!(d.descendants().any(|n| n.is(element)));
            assert!(
                chart.contains("Data!$B$2:$B$3")
                    && chart.contains("<c:v>7.5</c:v>")
                    && chart.contains("Income &lt; costs")
            );
            assert!(sheet.contains("<v>7.5</v>") && !sheet.contains("<f>"));
            if kind != "Scatter" {
                assert!(sheet.contains("=X()"))
            }
            let drawing = book.pack.rels(SHEET).remove("drawing1").unwrap();
            let chart_ref = book.pack.rels(&drawing.target).remove("chart1").unwrap();
            assert!(!drawing.outside && !chart_ref.outside);
            assert_eq!(chart_ref.target, CHART);
        }
    }
    #[test]
    fn chart_refuses_invalid_axes_negative_pie_values_and_different_series_lengths() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("Bad.xlsx");
        for (kind, v) in [
            ("Not supported", vec![2, 3]),
            ("Pie", vec![-1, 2]),
            ("Area", vec![1]),
            ("Scatter", vec![1, 2]),
        ] {
            let p = json!({"kind":kind,"title":"Sample","labels":["A","B"],"series":[{"name":"Test","values":v}]});
            assert!(chart(&p, &path).is_err());
            assert!(!path.exists());
        }
    }
}
