//! Charts that stand in a sheet and are drawn from its cells. Only charts written here are written again. A chart from
//! another program keeps its own file and can only be moved, resized or removed.
use super::{attach, metadata::part, structure::Change, *};
use crate::builtin::pack::{Rel, Rels};
use crate::ooxml::{HEAD, REL};

pub(super) const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
pub(super) const D: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
pub(super) const TYPES: &str = "[Content_Types].xml";
/// Drawings measure in units of which a point of the screen has this many.
pub(super) const EMU: f64 = 9525.;
/// What one chart may show, so it stays readable and quick to draw.
pub const SERIES: usize = 8;
pub const POINTS: usize = 1000;
const MOST: usize = 64;

/// First and last row and column, counted from 1.
pub type Area = [usize; 4];

/// The upper left corner in a cell, counted from 1, with the distance from that cell and the size.
#[derive(Deserialize, serde::Serialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub row: usize,
    pub column: usize,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Deserialize, serde::Serialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Figure {
    pub kind: String,
    #[serde(default)]
    pub title: String,
    pub first_row: usize,
    pub last_row: usize,
    pub first_column: usize,
    pub last_column: usize,
    /// Each row is a series instead of each column.
    #[serde(default)]
    pub across: bool,
    /// The first cell of each series is its name.
    #[serde(default)]
    pub names: bool,
    /// The first line of cells has the labels.
    #[serde(default)]
    pub labels: bool,
    #[serde(default)]
    pub colours: Vec<String>,
    #[serde(default)]
    pub values: bool,
    #[serde(default)]
    pub legend: bool,
    #[serde(default)]
    pub trend: bool,
    #[serde(default)]
    pub x_title: String,
    #[serde(default)]
    pub y_title: String,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
}
fn bad() -> FfError {
    FfError::invalid("Choose up to 8 series with 1,000 values each for a chart.")
}
fn used() -> FfError {
    FfError::invalid("A chart uses these cells. Remove the chart or choose other cells for it first.")
}
fn whole(n: usize, most: usize) -> bool {
    (1..=most).contains(&n)
}

impl Place {
    pub(super) fn check(&self) -> Result<()> {
        let size = |n: f64| n.is_finite() && (40. ..=4000.).contains(&n);
        let gap = |n: f64| n.is_finite() && (0. ..=4000.).contains(&n);
        if whole(self.row, 1_048_576)
            && whole(self.column, 16_384)
            && size(self.width)
            && size(self.height)
            && gap(self.x)
            && gap(self.y)
        {
            return Ok(());
        }
        Err(FfError::invalid(
            "Choose a smaller place inside the sheet for this chart.",
        ))
    }
    fn follow(&mut self, change: Change) -> Result<()> {
        let n = if change.row { &mut self.row } else { &mut self.column };
        // A chart stays when the line under its corner goes.
        *n = change.remap(*n)?.unwrap_or(*n);
        Ok(())
    }
}

/// The cells of one series: its name and its values.
pub struct Line {
    pub name: Option<Area>,
    pub values: Area,
}
impl Figure {
    /// The cells of the labels and of every series.
    pub fn cells(&self) -> (Option<Area>, Vec<Line>) {
        let turn = |[a, b, c, d]: Area| if self.across { [b, a, d, c] } else { [a, b, c, d] };
        let [top, left, bottom, right] = turn([self.first_row, self.first_column, self.last_row, self.last_column]);
        let (first, start) = (top + usize::from(self.names), left + usize::from(self.labels));
        let labels = self.labels.then(|| turn([first, left, bottom, left]));
        let lines = (start..=right)
            .take(SERIES + 1)
            .map(|c| Line {
                name: self.names.then(|| turn([top, c, top, c])),
                values: turn([first, c, bottom, c]),
            })
            .collect();
        (labels, lines)
    }
    pub(super) fn check(&self) -> Result<()> {
        let text = |s: &str| s.chars().count() <= 255 && !s.chars().any(char::is_control);
        let edge = |n: Option<f64>| n.is_none_or(|n| n.is_finite() && n.abs() < 1e300);
        let (rows, columns) = (
            self.last_row.checked_sub(self.first_row).ok_or_else(bad)? + 1,
            self.last_column.checked_sub(self.first_column).ok_or_else(bad)? + 1,
        );
        let (long, wide) = if self.across { (columns, rows) } else { (rows, columns) };
        let points = long.checked_sub(usize::from(self.names)).ok_or_else(bad)?;
        let series = wide.checked_sub(usize::from(self.labels)).ok_or_else(bad)?;
        let known = matches!(
            self.kind.as_str(),
            "Bar" | "Column" | "Stacked" | "Line" | "Area" | "Pie" | "Scatter"
        );
        if !known
            || !whole(self.first_row, 1_048_576)
            || !whole(self.last_row, 1_048_576)
            || !whole(self.first_column, 16_384)
            || !whole(self.last_column, 16_384)
            || !whole(points, POINTS)
            || !whole(series, SERIES)
            || self.kind == "Pie" && series != 1
            || self.kind == "Scatter" && !self.labels
            || ![&self.title, &self.x_title, &self.y_title].into_iter().all(|s| text(s))
            || !edge(self.min)
            || !edge(self.max)
            || self.min.zip(self.max).is_some_and(|(a, b)| a >= b)
            || self.colours.len() > SERIES
            || self
                .colours
                .iter()
                .any(|c| c.len() != 7 || !c.starts_with('#') || !c[1..].bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(bad());
        }
        Ok(())
    }
    fn follow(&self, change: Change) -> Result<Option<Self>> {
        let mut next = self.clone();
        let (lo, hi) = if change.row {
            (&mut next.first_row, &mut next.last_row)
        } else {
            (&mut next.first_column, &mut next.last_column)
        };
        // A row that moves within its own chart, or into another place of it, only changes the order.
        let moved = match (change.to, change.remap_range(*lo, *hi)) {
            (Some(_), Err(_)) => Some((*lo, *hi)),
            (_, found) => found?,
        };
        let Some(range) = moved else { return Ok(None) };
        (*lo, *hi) = range;
        Ok(next.check().is_ok().then_some(next))
    }
    /// The part of the workbook that holds this chart.
    fn render(&self, sheet: &str) -> String {
        let quoted = sheet.replace('\'', "''");
        let place = |[a, b, c, d]: Area| {
            let cell = |r: usize, c: usize| format!("${}${r}", column(c - 1));
            let area = if (a, b) == (c, d) {
                cell(a, b)
            } else {
                format!("{}:{}", cell(a, b), cell(c, d))
            };
            format!("<c:f>{}</c:f>", x(&format!("'{quoted}'!{area}")))
        };
        let words = |s: &str| {
            format!(
                r#"<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#,
                x(s)
            )
        };
        let titled = |s: &str| if s.is_empty() { String::new() } else { words(s) };
        let kind = self.kind.as_str();
        let (pie, scatter) = (kind == "Pie", kind == "Scatter");
        let fill = |i: usize| {
            self.colours
                .get(i % self.colours.len().max(1))
                .map_or(String::new(), |c| {
                    format!(
                        r#"<a:solidFill><a:srgbClr val="{}"/></a:solidFill>"#,
                        c[1..].to_ascii_uppercase()
                    )
                })
        };
        let (tag, setup) = match kind {
            "Bar" => (
                "barChart",
                r#"<c:barDir val="bar"/><c:grouping val="clustered"/><c:varyColors val="0"/>"#,
            ),
            "Column" => (
                "barChart",
                r#"<c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>"#,
            ),
            "Stacked" => (
                "barChart",
                r#"<c:barDir val="col"/><c:grouping val="stacked"/><c:varyColors val="0"/>"#,
            ),
            "Line" => ("lineChart", r#"<c:grouping val="standard"/><c:varyColors val="0"/>"#),
            "Area" => ("areaChart", r#"<c:grouping val="standard"/><c:varyColors val="0"/>"#),
            "Scatter" => (
                "scatterChart",
                r#"<c:scatterStyle val="lineMarker"/><c:varyColors val="0"/>"#,
            ),
            _ => ("pieChart", r#"<c:varyColors val="1"/>"#),
        };
        let (labels, lines) = self.cells();
        let mut xml = format!(
            r#"{HEAD}<c:chartSpace xmlns:c="{C}" xmlns:a="{A}"><c:roundedCorners val="0"/><c:chart>{}<c:autoTitleDeleted val="{}"/><c:plotArea><c:layout/><c:{tag}>{setup}"#,
            titled(&self.title),
            u8::from(self.title.is_empty())
        );
        for (i, line) in lines.iter().enumerate() {
            xml.push_str(&format!(r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/>"#));
            if let Some(name) = line.name {
                xml.push_str(&format!("<c:tx><c:strRef>{}</c:strRef></c:tx>", place(name)));
            }
            let own = fill(i);
            match kind {
                "Scatter" => xml.push_str(&format!(
                    r#"<c:spPr><a:ln><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val="circle"/><c:size val="6"/>{}</c:marker>"#,
                    if own.is_empty() { String::new() } else { format!("<c:spPr>{own}</c:spPr>") }
                )),
                "Pie" if !own.is_empty() => {
                    let [a, b, c, d] = line.values;
                    for j in 0..(c - a + d - b + 1) {
                        xml.push_str(&format!(
                            r#"<c:dPt><c:idx val="{j}"/><c:bubble3D val="0"/><c:spPr>{}</c:spPr></c:dPt>"#,
                            fill(j)
                        ));
                    }
                }
                "Line" => {
                    if !own.is_empty() {
                        xml.push_str(&format!(r#"<c:spPr><a:ln w="28575">{own}</a:ln></c:spPr>"#));
                    }
                    xml.push_str(r#"<c:marker><c:symbol val="none"/></c:marker>"#);
                }
                _ if !own.is_empty() => xml.push_str(&format!("<c:spPr>{own}</c:spPr>")),
                _ => {}
            }
            if matches!(kind, "Bar" | "Column" | "Stacked") {
                xml.push_str(r#"<c:invertIfNegative val="0"/>"#);
            }
            if self.trend && matches!(kind, "Bar" | "Column" | "Line" | "Scatter") {
                xml.push_str(r#"<c:trendline><c:trendlineType val="linear"/><c:dispRSqr val="0"/><c:dispEq val="0"/></c:trendline>"#);
            }
            let (first, second) = if scatter { ("xVal", "yVal") } else { ("cat", "val") };
            if let Some(labels) = labels {
                let list = if scatter { "numRef" } else { "strRef" };
                xml.push_str(&format!(
                    "<c:{first}><c:{list}>{}</c:{list}></c:{first}>",
                    place(labels)
                ));
            }
            xml.push_str(&format!(
                "<c:{second}><c:numRef>{}</c:numRef></c:{second}>",
                place(line.values)
            ));
            if matches!(kind, "Line" | "Scatter") {
                xml.push_str(r#"<c:smooth val="0"/>"#);
            }
            xml.push_str("</c:ser>");
        }
        let (value, percent) = (self.values && !pie, self.values && pie);
        xml.push_str(&format!(
            r#"<c:dLbls><c:showLegendKey val="0"/><c:showVal val="{}"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="{}"/><c:showBubbleSize val="0"/></c:dLbls>"#,
            u8::from(value),
            u8::from(percent)
        ));
        match kind {
            "Bar" | "Column" => xml.push_str(r#"<c:gapWidth val="60"/>"#),
            "Stacked" => xml.push_str(r#"<c:gapWidth val="60"/><c:overlap val="100"/>"#),
            "Line" => xml.push_str(r#"<c:marker val="1"/>"#),
            "Pie" => xml.push_str(r#"<c:firstSliceAng val="0"/>"#),
            _ => {}
        }
        if !pie {
            xml.push_str(r#"<c:axId val="1"/><c:axId val="2"/>"#);
        }
        xml.push_str(&format!("</c:{tag}>"));
        if !pie {
            let bar = kind == "Bar";
            let limit = |name: &str, n: Option<f64>| n.map_or(String::new(), |n| format!(r#"<c:{name} val="{n}"/>"#));
            // A list of bars reads from the top, as its cells do.
            let order = if bar { "maxMin" } else { "minMax" };
            let first = if scatter { "valAx" } else { "catAx" };
            xml.push_str(&format!(
                r#"<c:{first}><c:axId val="1"/><c:scaling><c:orientation val="{order}"/></c:scaling><c:delete val="0"/><c:axPos val="{}"/>{}<c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="low"/><c:crossAx val="2"/><c:crosses val="autoZero"/></c:{first}>"#,
                if bar { "l" } else { "b" },
                titled(&self.x_title)
            ));
            xml.push_str(&format!(
                r#"<c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/>{}{}</c:scaling><c:delete val="0"/><c:axPos val="{}"/><c:majorGridlines/>{}<c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="1"/><c:crosses val="{}"/></c:valAx>"#,
                limit("max", self.max),
                limit("min", self.min),
                if bar { "b" } else { "l" },
                titled(&self.y_title),
                if bar { "max" } else { "autoZero" }
            ));
        }
        xml.push_str("</c:plotArea>");
        if self.legend {
            xml.push_str(r#"<c:legend><c:legendPos val="b"/><c:overlay val="0"/></c:legend>"#);
        }
        xml.push_str(r#"<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart></c:chartSpace>"#);
        xml
    }
}

/// The sheet and the cells a chart takes something from.
fn source(formula: &str) -> Option<(String, Area)> {
    let (sheet, cells) = formula.trim().rsplit_once('!')?;
    let name = match sheet.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        Some(inner) => inner.replace("''", "'"),
        None if sheet.contains(['\'', '[', ':', '(']) => return None,
        None => sheet.to_owned(),
    };
    let [a, b, c, d] = crate::builtin::xlsx::area(cells)?;
    Some((name, [a + 1, b + 1, c + 1, d + 1]))
}
fn words(node: Option<El>) -> String {
    let all = node.into_iter().flat_map(|n| n.descendants());
    all.filter(|n| n.is("t")).map(|n| n.words()).collect::<String>()
}
/// What a chart shows, as far as it can be drawn here, and the name of the sheet with its cells.
fn understood(root: El) -> Option<(Figure, String)> {
    let chart = root.kid("chart")?;
    let area = chart.kid("plotArea")?;
    let mut plots = area
        .children()
        .filter(|n| n.is_element() && n.tag_name().name().ends_with("Chart"));
    let plot = plots.next()?;
    if plots.next().is_some() {
        return None;
    }
    let value = |n: El, name: &str| n.kid(name).and_then(|k| k.at("val").map(str::to_owned));
    let grouping = value(plot, "grouping").unwrap_or_default();
    let kind = match plot.tag_name().name() {
        "barChart" if value(plot, "barDir").as_deref() == Some("bar") && grouping == "clustered" => "Bar",
        "barChart" if value(plot, "barDir").as_deref() == Some("bar") => return None,
        "barChart" if grouping == "clustered" => "Column",
        "barChart" if grouping == "stacked" => "Stacked",
        "lineChart" if grouping == "standard" => "Line",
        "areaChart" if grouping == "standard" => "Area",
        "scatterChart" => "Scatter",
        "pieChart" => "Pie",
        _ => return None,
    };
    let mut sheet = None;
    let mut read = |n: Option<El>| -> Option<Area> {
        let f = n?.descendants().find(|n| n.is("f"))?.words();
        let (name, cells) = source(&f)?;
        (*sheet.get_or_insert(name.clone()) == name).then_some(cells)
    };
    let mut colours = Vec::new();
    let mut found: Vec<(Option<Area>, Option<Area>, Area)> = Vec::new();
    let mut trend = false;
    for one in plot.kids("ser").take(SERIES + 1) {
        let name = match one.kid("tx") {
            Some(tx) => Some(read(Some(tx))?),
            None => None,
        };
        let labels = match one.kid("cat").or(one.kid("xVal")) {
            Some(cat) => Some(read(Some(cat))?),
            None => None,
        };
        let values = read(one.kid("val").or(one.kid("yVal")))?;
        found.push((name, labels, values));
        trend |= one.kid("trendline").is_some();
        let looks: Vec<El> = if kind == "Pie" {
            one.kids("dPt").filter_map(|d| d.kid("spPr")).collect()
        } else if kind == "Scatter" {
            one.kid("marker").and_then(|m| m.kid("spPr")).into_iter().collect()
        } else {
            one.kid("spPr").into_iter().collect()
        };
        for look in looks {
            let colour = look.descendants().find(|n| n.is("srgbClr")).and_then(|n| n.at("val"));
            if let Some(c) = colour.filter(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit())) {
                colours.push(format!("#{}", c.to_ascii_lowercase()));
            }
        }
    }
    let &(name, labels, first) = found.first()?;
    let last = found.last()?.2;
    let across = first[0] == first[2] && (first[1] != first[3] || last[0] != first[0]);
    let mut all = [first[0], first[1], last[2], last[3]];
    for extra in [name, labels].into_iter().flatten() {
        all = [
            all[0].min(extra[0]),
            all[1].min(extra[1]),
            all[2].max(extra[2]),
            all[3].max(extra[3]),
        ];
    }
    // Colours that go round in the same order are kept once.
    let round = (1..=colours.len()).find(|n| colours.iter().enumerate().all(|(i, c)| *c == colours[i % n]));
    colours.truncate(round.unwrap_or(0).min(SERIES));
    let axes: Vec<El> = area
        .children()
        .filter(|n| matches!(n.tag_name().name(), "catAx" | "valAx" | "dateAx"))
        .collect();
    let limit = |name| {
        let scale = axes.last().and_then(|a| a.kid("scaling"))?;
        value(scale, name)?.parse::<f64>().ok()
    };
    let shown = plot.kid("dLbls").is_some_and(|d| {
        ["showVal", "showPercent"]
            .iter()
            .any(|k| value(d, k).as_deref() == Some("1"))
    });
    let figure = Figure {
        kind: kind.into(),
        title: words(chart.kid("title")),
        first_row: all[0],
        first_column: all[1],
        last_row: all[2],
        last_column: all[3],
        across,
        names: name.is_some(),
        labels: labels.is_some(),
        colours,
        values: shown,
        legend: chart.kid("legend").is_some(),
        trend,
        x_title: words(axes.first().and_then(|a| a.kid("title"))),
        y_title: words(axes.get(1).and_then(|a| a.kid("title"))),
        min: limit("min"),
        max: limit("max"),
    };
    figure.check().ok()?;
    let (want, lines) = figure.cells();
    let same = lines.len() == found.len()
        && lines
            .iter()
            .zip(&found)
            .all(|(l, f)| l.name == f.0 && want == f.1 && l.values == f.2);
    same.then_some((figure, sheet?))
}
/// Whether a chart is exactly one that was written here, so writing it again loses nothing.
fn ours(src: &str, figure: &Figure, sheet: &str) -> bool {
    let bare = |s: &str| {
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        // How a program puts quotes around the name of a sheet does not matter.
        while let Some((before, after)) = rest.split_once("<c:f>") {
            out.push_str(before);
            rest = after.split_once("</c:f>").map_or("", |(_, r)| r);
        }
        out + rest
    };
    bare(src) == bare(&figure.render(sheet))
}

/// The chart in a frame of a drawing: its number and the name of its part.
fn framed<'a>(anchor: El<'a, '_>, rels: &Rels) -> Option<(usize, String)> {
    let frame = anchor.kid("graphicFrame")?;
    let id = frame.kid("nvGraphicFramePr")?.kid("cNvPr")?.at("id")?.parse().ok()?;
    let chart = frame.descendants().find(|n| n.is("chart"))?;
    let rel: &Rel = rels.get(chart.rel("id")?)?;
    (rel.kind == "chart" && !rel.outside).then(|| (id, rel.target.clone()))
}
fn anchors<'a, 'i>(root: El<'a, 'i>) -> impl Iterator<Item = El<'a, 'i>> {
    root.children()
        .filter(|n| matches!(n.tag_name().name(), "twoCellAnchor" | "oneCellAnchor"))
}
fn corner(node: El) -> Option<[f64; 4]> {
    let n = |k: &str| {
        node.kid(k)?
            .words()
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
    };
    Some([n("row")?, n("rowOff")? / EMU, n("col")?, n("colOff")? / EMU])
}
/// The highest number that a chart can have here.
pub(super) const LAST: u64 = u32::MAX as u64 / 2;
/// The charts of a sheet, written as the steps that would make them, and the highest number that is taken. `chart` gives
/// the text of a part, `width` that of a column counted from 0, and `high` that of all rows from one to before another.
pub(crate) fn listed(
    drawing: &str,
    rels: &Rels,
    sheet: &str,
    mut chart: impl FnMut(&str) -> Option<String>,
    width: impl Fn(usize) -> f64,
    high: impl Fn(usize, usize) -> f64,
) -> (Vec<Value>, u64) {
    let Ok(doc) = tree(drawing) else { return (vec![], 0) };
    let ids = doc.descendants().filter(|n| n.is("cNvPr"));
    let ids = ids.filter_map(|n| n.at("id")?.parse::<u64>().ok());
    let last = ids.filter(|n| *n < LAST).max().unwrap_or(0);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for anchor in anchors(doc.root_element()) {
        let Some((id, target)) = framed(anchor, rels) else {
            continue;
        };
        let Some([row, y, column, left]) = anchor.kid("from").and_then(corner) else {
            continue;
        };
        if out.len() == MOST
            || !seen.insert(id)
            || !(0. ..1_048_576.).contains(&row)
            || !(0. ..16_384.).contains(&column)
        {
            continue;
        }
        let (wide, tall) = if let Some([r, b, c, right]) = anchor.kid("to").and_then(corner) {
            let across: f64 = (column as usize..(c as usize).min(16_384)).map(&width).sum();
            let down = high(row as usize, (r as usize).min(1_048_576));
            (across + right - left, down + b - y)
        } else if let Some(ext) = anchor.kid("ext") {
            let n = |k| ext.at(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.) / EMU;
            (n("cx"), n("cy"))
        } else {
            continue;
        };
        let place = Place {
            row: row as usize + 1,
            column: column as usize + 1,
            x: left.clamp(0., 4000.).round(),
            y: y.clamp(0., 4000.).round(),
            width: wide.clamp(40., 4000.).round(),
            height: tall.clamp(40., 4000.).round(),
        };
        let src = chart(&target).unwrap_or_default();
        let parsed = tree(&src).ok();
        let root = parsed.as_ref().map(|d| d.root_element());
        let known = root.and_then(understood);
        let own = known
            .as_ref()
            .is_some_and(|(f, from)| from == sheet && ours(&src, f, from));
        let title = words(root.and_then(|r| r.kid("chart")).and_then(|c| c.kid("title")));
        // Cells of another sheet are not at hand, so such a chart is only named.
        let look = known.filter(|(_, from)| from == sheet).map(|(f, _)| f);
        out.push(json!({"op":"chart","id":id,"place":place,"look":look,"own":own,"title":title}));
    }
    (out, last)
}

/// Moves a chart that is only a change, or one of the file that is shown, along with rows or columns.
pub(super) fn follow(step: &Value, change: Change) -> Result<Option<Value>> {
    let mut next = step.clone();
    if !step["place"].is_null() {
        let mut place: Place = serde_json::from_value(step["place"].clone()).map_err(|_| invalid())?;
        place.follow(change)?;
        next["place"] = json!(place);
    }
    if !step["look"].is_null() {
        let look: Figure = serde_json::from_value(step["look"].clone()).map_err(|_| invalid())?;
        next["look"] = json!(look.follow(change)?);
        if next["look"].is_null() {
            return Err(used());
        }
    }
    Ok(Some(next))
}
/// Checks a chart step before it is taken.
pub fn chart_checked(step: &Value) -> Result<()> {
    // Some programs count from 0.
    if step["id"].as_u64().is_none_or(|n| n > LAST) {
        return Err(invalid());
    }
    if !step["place"].is_null() {
        let place: Place = serde_json::from_value(step["place"].clone()).map_err(|_| invalid())?;
        place.check()?;
    }
    if !step["look"].is_null() {
        let look: Figure = serde_json::from_value(step["look"].clone()).map_err(|_| bad())?;
        look.check()?;
    }
    Ok(())
}

/// The drawing of a sheet and the parts it leads to. A sheet without one gets an empty drawing when `make` is set.
pub(super) fn drawing(
    book: &mut Book,
    changed: &mut HashMap<String, String>,
    sheet: &str,
    make: bool,
) -> Result<Option<String>> {
    let (path, rels) = attach::beside_sheet(book, changed, sheet)?;
    let doc = tree(&rels)?;
    let mut found = doc
        .root_element()
        .kids("Relationship")
        .filter(|r| r.at("Type").is_some_and(|t| t.ends_with("/drawing")));
    if let Some(rel) = found.next() {
        if found.next().is_some() {
            return Err(unsupported());
        }
        return attach::full(rel.at("Target").ok_or_else(unsupported)?).map(Some);
    }
    if !make {
        return Ok(None);
    }
    let src = part(book, changed, sheet)?;
    let sheet_doc = tree(&src)?;
    if sheet_doc.root_element().kid("drawing").is_some() {
        return Err(unsupported());
    }
    let name = free(book, changed, "xl/drawings/drawing")?;
    let target = name.replacen("xl/", "../", 1);
    let (rels, id) = attach::relate(&rels, "drawing", &target, false)?;
    changed.insert(path, rels);
    let mark = format!(r#"<drawing xmlns:r="{REL}" r:id="{id}"/>"#);
    let next = attach::place(&src, sheet_doc.root_element(), "drawing", mark)?;
    changed.insert(sheet.to_owned(), next);
    changed.insert(
        name.clone(),
        format!(r#"{HEAD}<xdr:wsDr xmlns:xdr="{D}" xmlns:a="{A}"></xdr:wsDr>"#),
    );
    declare(book, changed, &name, "drawing")?;
    Ok(Some(name))
}
pub(super) fn free(book: &Book, changed: &HashMap<String, String>, start: &str) -> Result<String> {
    let names: HashSet<String> = book
        .pack
        .names()
        .into_iter()
        .chain(changed.keys().map(|n| n.to_lowercase()))
        .collect();
    (1..100_000)
        .map(|n| format!("{start}{n}.xml"))
        .find(|n| !names.contains(&n.to_lowercase()))
        .ok_or_else(large)
}
fn declare(book: &mut Book, changed: &mut HashMap<String, String>, name: &str, kind: &str) -> Result<()> {
    let item = format!(
        r#"<Override PartName="/{name}" ContentType="application/vnd.openxmlformats-officedocument.{kind}+xml"/>"#
    );
    let types = part(book, changed, TYPES)?;
    changed.insert(TYPES.into(), super::metadata::add_item(&types, &item)?);
    Ok(())
}
fn sized(place: &Place) -> (String, String) {
    let far = |n: f64| (n * EMU).round() as i64;
    (
        format!(
            "<xdr:from><xdr:col>{}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:from>",
            place.column - 1,
            far(place.x),
            place.row - 1,
            far(place.y)
        ),
        format!(r#"<xdr:ext cx="{}" cy="{}"/>"#, far(place.width), far(place.height)),
    )
}
/// Adds, changes or removes one chart. The parts that are no longer in use are given back.
pub(super) fn put(
    book: &mut Book,
    changed: &mut HashMap<String, String>,
    (sheet, path): (&str, &str),
    id: usize,
    place: Option<&Place>,
    look: Option<&Figure>,
) -> Result<Vec<String>> {
    if let Some(place) = place {
        place.check()?;
    }
    if let Some(look) = look {
        look.check()?;
    }
    let Some(name) = drawing(book, changed, path, place.is_some() && look.is_some())? else {
        // It was only a change, and it was taken back.
        return if place.is_none() && look.is_none() {
            Ok(vec![])
        } else {
            Err(missing())
        };
    };
    let rels_path = attach::beside(&name)?;
    let src = part(book, changed, &name)?;
    let doc = tree(&src)?;
    let root = doc.root_element();
    let (_, own_rels) = attach::beside_sheet(book, changed, &name)?;
    let rels = links(&own_rels)?;
    let mut found = anchors(root)
        .filter_map(|a| Some((a, framed(a, &rels)?)))
        .filter(|(_, f)| f.0 == id);
    let old = found.next();
    if found.next().is_some() {
        return Err(unsupported());
    }
    let Some((anchor, (_, target))) = old else {
        let (Some(place), Some(look)) = (place, look) else {
            return if place.is_none() && look.is_none() {
                Ok(vec![])
            } else {
                Err(missing())
            };
        };
        if id == 0 || root.tag_name().namespace() != Some(D) || anchors(root).count() >= 10_000 {
            return Err(unsupported());
        }
        // Other programs name this space in a way of their own, or not at all.
        let space = match root.lookup_namespace_uri(Some("xdr")) == Some(D) {
            true => String::new(),
            false => format!(r#" xmlns:xdr="{D}""#),
        };
        let target = free(book, changed, "xl/charts/chart")?;
        let (rels, rid) = attach::relate(&own_rels, "chart", &target.replacen("xl/", "../", 1), false)?;
        let (from, ext) = sized(place);
        let item = format!(
            r#"<xdr:oneCellAnchor{space}>{from}{ext}<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="{id}" name="Chart {id}"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off xmlns:a="{A}" x="0" y="0"/><a:ext xmlns:a="{A}" cx="0" cy="0"/></xdr:xfrm><a:graphic xmlns:a="{A}"><a:graphicData uri="{C}"><c:chart xmlns:c="{C}" xmlns:r="{REL}" r:id="{rid}"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:oneCellAnchor>"#
        );
        // An empty drawing may be written as a single tag.
        let end = src.rfind("</").ok_or_else(unsupported)?;
        let next = patch(&src, vec![(end..end, item)])?;
        changed.insert(rels_path, rels);
        changed.insert(target.clone(), look.render(sheet));
        changed.insert(name, next);
        declare(book, changed, &target, "drawingml.chart")?;
        return Ok(vec![]);
    };
    if place.is_none() && look.is_none() {
        let next = patch(&src, vec![(anchor.range(), String::new())])?;
        let rid = rels.iter().find(|(_, r)| r.target == target).map(|(id, _)| id.clone());
        let shared = src.matches(&format!("\"{}\"", rid.as_deref().unwrap_or(""))).count() > 1;
        changed.insert(name, next);
        // A part with parts of its own stays in the file, where nothing leads to it from the sheet any more.
        let beside = attach::beside(&target)?.to_lowercase();
        if shared || book.pack.names().contains(&beside) {
            return Ok(vec![]);
        }
        let rid = rid.ok_or_else(unsupported)?;
        changed.insert(rels_path, super::metadata::remove_item(&own_rels, "Id", &rid)?);
        let types = part(book, changed, TYPES)?;
        changed.insert(
            TYPES.into(),
            super::metadata::remove_item(&types, "PartName", &format!("/{target}"))?,
        );
        changed.remove(&target);
        let in_file = book.pack.names().contains(&target.to_lowercase());
        return Ok(if in_file { vec![target] } else { vec![] });
    }
    if let Some(look) = look {
        let old = part(book, changed, &target)?;
        let parsed = tree(&old)?;
        let own = understood(parsed.root_element()).is_some_and(|(f, from)| ours(&old, &f, &from));
        if !own {
            return Err(FfError::invalid(
                "This chart comes from another program. It can be moved, resized or removed here.",
            ));
        }
        changed.insert(target, look.render(sheet));
    }
    if let Some(place) = place {
        // The new corner is written with the name of the space that the anchor has. It can be without one.
        let tag = src[anchor.range()]
            .trim_start_matches('<')
            .split(|c: char| c.is_whitespace() || c == '>')
            .next()
            .unwrap_or("");
        let prefix = tag.strip_suffix(anchor.tag_name().name()).ok_or_else(unsupported)?;
        if anchor.lookup_namespace_uri(prefix.strip_suffix(':')) != Some(D) {
            return Err(unsupported());
        }
        // What the old anchor names for the parts in it stays known to them.
        let mut spaces = String::new();
        for own in anchor.namespaces() {
            if root.lookup_namespace_uri(own.name()) != Some(own.uri()) {
                let name = own.name().map_or(String::new(), |n| format!(":{n}"));
                spaces.push_str(&format!(r#" xmlns{name}="{}""#, x(own.uri())));
            }
        }
        let frame = anchor.kid("graphicFrame").ok_or_else(unsupported)?;
        let data = anchor.kid("clientData").map_or("", |d| &src[d.range()]);
        let (from, ext) = sized(place);
        // A chart that only moves keeps its size to the last digit.
        let size = |k: &str, own: f64| {
            let old = anchor.kid("ext").and_then(|e| e.number(k));
            old.is_some_and(|n| (n / EMU).clamp(40., 4000.).round() == own)
        };
        let ext = match anchor.kid("ext") {
            Some(old) if size("cx", place.width) && size("cy", place.height) => src[old.range()].to_owned(),
            _ => ext.replace("xdr:", prefix),
        };
        let item = format!(
            "<{prefix}oneCellAnchor{spaces}>{}{ext}{}{data}</{prefix}oneCellAnchor>",
            from.replace("xdr:", prefix),
            &src[frame.range()]
        );
        let next = patch(&src, vec![(anchor.range(), item)])?;
        changed.insert(name, next);
    }
    Ok(vec![])
}
fn links(rels: &str) -> Result<Rels> {
    let doc = tree(rels)?;
    let mut out = Rels::new();
    for rel in doc.root_element().kids("Relationship") {
        let (Some(id), Some(kind), Some(target)) = (rel.at("Id"), rel.at("Type"), rel.at("Target")) else {
            return Err(unsupported());
        };
        let outside = rel.at("TargetMode") == Some("External");
        let kind = kind.rsplit('/').next().unwrap_or("").to_owned();
        let target = if outside || kind != "chart" {
            target.to_owned()
        } else {
            attach::full(target)?
        };
        out.insert(id.to_owned(), Rel { kind, target, outside });
    }
    Ok(out)
}

/// Moves the pictures and charts on a sheet along with its rows and columns.
pub(super) fn shift(book: &mut Book, changed: &mut HashMap<String, String>, path: &str, change: Change) -> Result<()> {
    let Some(name) = drawing(book, changed, path, false)? else {
        return Ok(());
    };
    let src = part(book, changed, &name)?;
    let doc = tree(&src)?;
    let key = if change.row { "row" } else { "col" };
    let mut changes = Vec::new();
    let mut done = HashSet::new();
    for anchor in doc.root_element().children().filter(|n| n.is_element()) {
        if super::picture::shifted(&src, anchor, change, &mut changes)? {
            done.insert(anchor.id());
        }
    }
    for node in doc.descendants().filter(|n| n.is(key)) {
        // Pictures of a known form have followed already.
        if node.ancestors().nth(2).is_some_and(|a| done.contains(&a.id())) {
            continue;
        }
        let known = node.parent().is_some_and(|p| p.is("from") || p.is("to"));
        let at: usize = node.words().trim().parse().map_err(|_| unsupported())?;
        if !known {
            return Err(unsupported());
        }
        let next = change.remap(at + 1)?.unwrap_or(at + 1) - 1;
        if next != at {
            let raw = &src[node.range()];
            let start = node.range().start + raw.find('>').ok_or_else(unsupported)? + 1;
            let end = node.range().start + raw.rfind("</").ok_or_else(unsupported)?;
            changes.push((start..end, next.to_string()));
        }
    }
    let next = patch(&src, changes)?;
    changed.insert(name, next);
    Ok(())
}
/// Lets every chart of the workbook follow the cells of the sheet whose rows or columns move.
pub(super) fn retarget(
    book: &mut Book,
    changed: &mut HashMap<String, String>,
    sheet: &str,
    change: Change,
) -> Result<()> {
    let mut names: Vec<String> = book
        .pack
        .names()
        .into_iter()
        .chain(changed.keys().cloned())
        .filter(|n| n.starts_with("xl/charts/chart") && n.ends_with(".xml"))
        .collect();
    names.sort();
    names.dedup();
    for name in names {
        let src = part(book, changed, &name)?;
        let doc = tree(&src)?;
        // A chart from here takes a new row or column between its cells along, also right after the names.
        if let Some((look, from)) = understood(doc.root_element()).filter(|(f, from)| ours(&src, f, from)) {
            if from.to_lowercase() == sheet.to_lowercase() {
                let next = look.follow(change)?.ok_or_else(used)?;
                changed.insert(name, next.render(&from));
            }
            continue;
        }
        let mut changes = Vec::new();
        for node in doc
            .descendants()
            .filter(|n| n.is("f") && n.tag_name().namespace() == Some(C))
        {
            let old = node.words();
            let new = change.scoped(&old, sheet, false)?;
            if new == old {
                continue;
            }
            let raw = &src[node.range()];
            let start = node.range().start + raw.find('>').ok_or_else(unsupported)? + 1;
            let end = node.range().start + raw.rfind("</").ok_or_else(unsupported)?;
            changes.push((start..end, x(&new)));
        }
        if !changes.is_empty() {
            let next = patch(&src, changes)?;
            changed.insert(name, next);
        }
    }
    Ok(())
}
