//! Round-trip the simple table layout we can write. Keep unfamiliar layouts
//! read-only, with their original XML preserved even when neighbouring text changes.
use super::{bad, large, run, Node, Result, W};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Grid {
    pub rows: Vec<Vec<String>>,
    pub original: bool,
    pub header: bool,
    pub spans: Vec<Vec<usize>>,
    pub widths: Vec<u32>,
    #[serde(skip_serializing_if = "Design::plain")]
    pub design: Design,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Design {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u8>,
    pub position: String,
    pub borders: String,
    pub heading: String,
    pub striped: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<u8>,
    pub vertical: String,
    pub columns: Vec<String>,
    pub keep_rows: bool,
}

impl Design {
    fn plain(&self) -> bool {
        *self == Self::default()
    }

    fn valid(&self, cols: usize) -> bool {
        let alignment = |v: &str| matches!(v, "" | "center" | "right");
        self.width.is_none_or(|w| (25..=100).contains(&w))
            && self.padding.is_none_or(|p| p <= 12)
            && alignment(&self.position)
            && matches!(self.borders.as_str(), "" | "rows" | "none")
            && matches!(self.heading.as_str(), "" | "1E3A5F" | "115E59" | "63396B")
            && matches!(self.vertical.as_str(), "" | "center" | "bottom")
            && (self.columns.is_empty() || self.columns.len() == cols && self.columns.iter().all(|s| alignment(s)))
    }

    // Grid widths are always in twips. Word scales this nominal grid to the requested fraction of the text area.
    fn twips(&self) -> u32 {
        u32::from(self.width.unwrap_or(100)) * 90
    }

    fn properties(&self) -> String {
        let mut out = String::from("<w:tbl><w:tblPr>");
        if let Some(width) = self.width {
            out.push_str(&format!(r#"<w:tblW w:w="{}" w:type="pct"/>"#, u32::from(width) * 50));
        } else {
            out.push_str(r#"<w:tblW w:w="9000" w:type="dxa"/>"#);
        }
        if !self.position.is_empty() {
            out.push_str(&format!(r#"<w:jc w:val="{}"/>"#, self.position));
        }
        out.push_str("<w:tblBorders>");
        for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
            if self.borders == "none" || self.borders == "rows" && matches!(side, "left" | "right" | "insideV") {
                out.push_str(&format!(r#"<w:{side} w:val="nil"/>"#));
            } else {
                out.push_str(&format!(r#"<w:{side} w:val="single" w:sz="4" w:color="BFCBD6"/>"#));
            }
        }
        out.push_str(r#"</w:tblBorders><w:tblLayout w:type="fixed"/>"#);
        if let Some(padding) = self.padding {
            let twips = u32::from(padding) * 20;
            out.push_str("<w:tblCellMar>");
            for side in ["top", "left", "bottom", "right"] {
                out.push_str(&format!(r#"<w:{side} w:w="{twips}" w:type="dxa"/>"#));
            }
            out.push_str("</w:tblCellMar>");
        }
        out.push_str("</w:tblPr><w:tblGrid>");
        out
    }
}
pub fn plain(rows: &[Vec<String>]) -> String {
    rows.iter().map(|r| r.join("\t")).collect::<Vec<_>>().join("\n")
}
impl Grid {
    fn span(&self, i: usize, j: usize) -> usize {
        self.spans.get(i).and_then(|row| row.get(j)).copied().unwrap_or(1)
    }
    fn check(&self) -> Result<usize> {
        let cols = self.rows.first().map_or(0, Vec::len);
        if !(1..=16).contains(&cols) || self.rows.len() > 100 || cols * self.rows.len() > 1000 {
            return Err(large());
        }
        if !self.design.valid(cols)
            || self.original && !self.design.plain()
            || !self.header && !self.design.heading.is_empty()
            || self.rows.len() == 1 && self.design.striped
        {
            return Err(bad());
        }
        if !self.widths.is_empty() && (self.widths.len() != cols || self.widths.iter().any(|w| !(1..=100).contains(w)))
        {
            return Err(bad());
        }
        if !self.spans.is_empty() && (self.spans.len() != self.rows.len() || self.spans.iter().any(|s| s.len() != cols))
        {
            return Err(bad());
        }
        for (i, row) in self.rows.iter().enumerate() {
            if row.len() != cols {
                return Err(bad());
            }
            let mut j = 0;
            while j < cols {
                let span = self.span(i, j);
                if span == 0 || span > cols - j || (j + 1..j + span).any(|k| self.span(i, k) != 0 || !row[k].is_empty())
                {
                    return Err(bad());
                }
                j += span;
            }
        }
        if self.rows.iter().flatten().map(String::len).sum::<usize>() > 512 << 10 {
            return Err(large());
        }
        Ok(cols)
    }
    pub(super) fn write(&self) -> Result<String> {
        let cols = self.check()?;
        let design = &self.design;
        let wide = design.twips();
        let widths: Vec<_> = if self.widths.len() == cols {
            let total: u32 = self.widths.iter().sum();
            self.widths.iter().map(|w| wide * w / total).collect()
        } else {
            vec![wide / cols as u32; cols]
        };
        let mut out = design.properties();
        for w in &widths {
            out.push_str(&format!("<w:gridCol w:w=\"{w}\"/>"))
        }
        out.push_str("</w:tblGrid>");
        for (i, row) in self.rows.iter().enumerate() {
            let heading = self.header && i == 0;
            out.push_str("<w:tr>");
            if heading || design.keep_rows {
                out.push_str("<w:trPr>");
                if design.keep_rows {
                    out.push_str("<w:cantSplit/>");
                }
                if heading {
                    out.push_str("<w:tblHeader/>");
                }
                out.push_str("</w:trPr>");
            }
            for (j, text) in row.iter().enumerate() {
                let span = self.span(i, j);
                if span == 0 {
                    continue;
                }
                let width: u32 = widths[j..j + span].iter().sum();
                out.push_str(&format!("<w:tc><w:tcPr><w:tcW w:w=\"{width}\" w:type=\"dxa\"/>"));
                if span > 1 {
                    out.push_str(&format!("<w:gridSpan w:val=\"{span}\"/>"))
                }
                if heading {
                    let fill = if design.heading.is_empty() {
                        "E8EFFF"
                    } else {
                        &design.heading
                    };
                    out.push_str(&format!(r#"<w:shd w:val="clear" w:fill="{fill}"/>"#));
                } else if design.striped && i % 2 == 1 {
                    out.push_str(r#"<w:shd w:val="clear" w:fill="F1F5F9"/>"#);
                }
                if !design.vertical.is_empty() {
                    out.push_str(&format!(r#"<w:vAlign w:val="{}"/>"#, design.vertical));
                }
                // An explicit cell margin replaces the old paragraph spacing, not adds to it.
                let gap = if design.padding.is_some() { 0 } else { 60 };
                out.push_str(&format!(r#"</w:tcPr><w:p><w:pPr><w:spacing w:before="{gap}" w:after="{gap}" w:line="240" w:lineRule="auto"/>"#));
                if let Some(align) = design.columns.get(j).filter(|s| !s.is_empty()) {
                    out.push_str(&format!(r#"<w:jc w:val="{align}"/>"#));
                }
                out.push_str("</w:pPr>");
                let style = if !heading {
                    ""
                } else if design.heading.is_empty() {
                    "<w:rPr><w:b/></w:rPr>"
                } else {
                    r#"<w:rPr><w:b/><w:color w:val="FFFFFF"/></w:rPr>"#
                };
                out.push_str(&run(text, style, false));
                out.push_str("</w:p></w:tc>");
            }
            out.push_str("</w:tr>");
        }
        out.push_str("</w:tbl>");
        Ok(out)
    }
}

fn part<'a, 'b>(node: Node<'a, 'b>, path: &str) -> Option<Node<'a, 'b>> {
    path.split('/')
        .try_fold(node, |n, name| n.children().find(|c| c.has_tag_name((W, name))))
}

// Infer the controls only as a candidate. A single different byte still makes the layout original.
fn design_of(n: Node<'_, '_>, grid: &Grid, cols: usize) -> Design {
    let val = |path| part(n, path).and_then(|p| p.attribute((W, "val")));
    let mut design = Design::default();
    if let Some(w) = part(n, "tblPr/tblW").filter(|w| w.attribute((W, "type")) == Some("pct")) {
        design.width = w
            .attribute((W, "w"))
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|w| (1250..=5000).contains(w))
            .map(|w| (w / 50) as u8);
    }
    if let Some(side @ ("center" | "right")) = val("tblPr/jc") {
        design.position = side.into();
    }
    if val("tblPr/tblBorders/top") == Some("nil") {
        design.borders = "none".into();
    } else if val("tblPr/tblBorders/left") == Some("nil") {
        design.borders = "rows".into();
    }
    design.padding = part(n, "tblPr/tblCellMar/top")
        .and_then(|w| w.attribute((W, "w"))?.parse::<u8>().ok())
        .map(|w| w / 20);
    design.keep_rows = part(n, "tr/trPr/cantSplit").is_some();
    if let Some(v @ ("center" | "bottom")) = val("tr/tc/tcPr/vAlign") {
        design.vertical = v.into();
    }
    for (i, tr) in n.children().filter(|v| v.has_tag_name((W, "tr"))).enumerate() {
        let fill = part(tr, "tc/tcPr/shd").and_then(|s| s.attribute((W, "fill")));
        if i == 0 && grid.header {
            if let Some(colour @ ("1E3A5F" | "115E59" | "63396B")) = fill {
                design.heading = colour.into();
            }
        } else if i == 1 {
            design.striped = fill == Some("F1F5F9");
        }
        let mut j = 0;
        for tc in tr.children().filter(|c| c.has_tag_name((W, "tc"))) {
            if let Some(align @ ("center" | "right")) = part(tc, "p/pPr/jc").and_then(|p| p.attribute((W, "val"))) {
                design.columns.resize_with(cols, String::new);
                design.columns[j] = align.into();
            }
            j += grid.span(i, j);
        }
    }
    design
}

pub(super) fn read(n: Node<'_, '_>, src: &str) -> Option<(Grid, bool)> {
    if !n.has_tag_name((W, "tbl")) || n.descendants().skip(1).any(|child| child.has_tag_name((W, "tbl"))) {
        return None;
    }
    let mut grid = Grid::default();
    for tr in n.children().filter(|v| v.has_tag_name((W, "tr"))) {
        if grid.rows.len() >= 100 {
            return None;
        }
        if grid.rows.is_empty() {
            grid.header = tr.descendants().any(|v| v.has_tag_name((W, "tblHeader")))
        }
        let mut row = vec![];
        let mut spans = vec![];
        for tc in tr.children().filter(|v| v.has_tag_name((W, "tc"))) {
            let span = tc
                .descendants()
                .find(|v| v.has_tag_name((W, "gridSpan")))
                .map_or(Some(1), |s| s.attribute((W, "val"))?.parse::<usize>().ok())?;
            if span == 0 || span > 16 || span + row.len() > 16 {
                return None;
            }
            let mut text = String::new();
            for node in tc.descendants().filter(Node::is_element) {
                if node.has_tag_name((W, "t")) {
                    text.push_str(node.text().unwrap_or_default())
                } else if node.has_tag_name((W, "br")) || node.has_tag_name((W, "p")) && !text.is_empty() {
                    text.push('\n')
                } else if node.has_tag_name((W, "tab")) {
                    text.push('\t')
                }
            }
            row.push(text);
            spans.push(span);
            for _ in 1..span {
                row.push(String::new());
                spans.push(0)
            }
        }
        grid.rows.push(row);
        grid.spans.push(spans);
    }
    let cols = grid.check().ok()?;
    if grid.spans.iter().flatten().all(|s| *s == 1) {
        grid.spans.clear()
    }
    grid.design = design_of(n, &grid, cols);
    let mut editable = grid.write().ok()? == src[n.range()];
    if !editable {
        let widths: Vec<u32> = n
            .children()
            .filter(|v| v.has_tag_name((W, "tblGrid")))
            .flat_map(|v| v.children())
            .filter_map(|v| v.attribute((W, "w"))?.parse().ok())
            .take(cols + 1)
            .collect();
        let wide = grid.design.twips();
        if widths.len() == cols && widths.iter().all(|w| (wide / 100..=wide).contains(w)) {
            grid.widths = widths.iter().map(|w| (100 * w + wide / 2) / wide).collect();
            editable = grid.write().ok()? == src[n.range()];
        }
        if !editable {
            grid.design = Design::default();
            grid.widths.clear();
            if widths.len() == cols && widths.iter().all(|w| (90..=9000).contains(w)) {
                grid.widths = widths.iter().map(|w| (w + 45) / 90).collect();
            }
        }
    }
    if !editable && editable_cells(n, cols) {
        grid.original = true;
        editable = true;
    }
    Some((grid, editable))
}

// A Word table need not have been created here to change a cell. Keep every
// other byte, including style references, cell shading and border settings.
fn editable_cells(n: Node<'_, '_>, cols: usize) -> bool {
    let Some(grid) = n.children().find(|c| c.has_tag_name((W, "tblGrid"))) else {
        return false;
    };
    if grid.children().filter(|c| c.has_tag_name((W, "gridCol"))).count() != cols {
        return false;
    }
    n.descendants().filter(|c| c.has_tag_name((W, "tc"))).all(|cell| {
        if cell.descendants().any(|c| c.has_tag_name((W, "vMerge"))) {
            return false;
        }
        let mut ps = cell.children().filter(|p| p.has_tag_name((W, "p")));
        let Some(p) = ps.next() else {
            return false;
        };
        ps.next().is_none()
            && p.children().filter(Node::is_element).all(|r| {
                r.has_tag_name((W, "pPr"))
                    || r.has_tag_name((W, "r"))
                        && r.children().filter(Node::is_element).all(|child| {
                            child.has_tag_name((W, "t"))
                                || child.has_tag_name((W, "rPr"))
                                || child.has_tag_name((W, "tab"))
                                || child.has_tag_name((W, "br")) && child.attributes().len() == 0
                        })
            })
    })
}

pub(super) fn write(grid: &Grid, original: Option<Node<'_, '_>>, src: &str) -> Result<String> {
    grid.check()?;
    let Some(node) = original else {
        return grid.write();
    };
    let (old, true) = read(node, src).ok_or_else(bad)? else {
        return Err(bad());
    };
    if old.original != grid.original {
        return Err(bad());
    }
    if !old.original {
        return grid.write();
    }
    if old.header != grid.header
        || old.widths != grid.widths
        || old.spans != grid.spans
        || old.rows.len() != grid.rows.len()
        || old.rows[0].len() != grid.rows[0].len()
    {
        return Err(bad());
    }
    let mut out = String::new();
    let mut at = node.range().start;
    for (i, tr) in node.children().filter(|c| c.has_tag_name((W, "tr"))).enumerate() {
        let mut j = 0;
        for cell in tr.children().filter(|c| c.has_tag_name((W, "tc"))) {
            let text = &grid.rows[i][j];
            if &old.rows[i][j] != text {
                let p = cell.children().find(|p| p.has_tag_name((W, "p"))).ok_or_else(bad)?;
                out.push_str(&src[at..p.range().start]);
                let raw = &src[p.range()];
                let open = raw.split_once('>').ok_or_else(bad)?.0.trim_end_matches('/');
                out.push_str(open);
                out.push('>');
                if let Some(props) = p.children().find(|c| c.has_tag_name((W, "pPr"))) {
                    out.push_str(&src[props.range()]);
                }
                let mut chars = text.chars().peekable();
                let mut runs = p.children().filter(|n| n.has_tag_name((W, "r"))).peekable();
                if runs.peek().is_none() {
                    out.push_str(&run(text, "", false));
                }
                while let Some(r) = runs.next() {
                    let style = r
                        .children()
                        .find(|c| c.has_tag_name((W, "rPr")))
                        .map_or("", |s| &src[s.range()]);
                    let count = if runs.peek().is_none() {
                        usize::MAX
                    } else {
                        r.children()
                            .filter(|t| t.has_tag_name((W, "t")))
                            .filter_map(|t| t.text())
                            .map(|s| s.chars().count())
                            .sum()
                    };
                    let piece: String = chars.by_ref().take(count).collect();
                    out.push_str(&run(&piece, style, false));
                }
                out.push_str("</w:p>");
                at = p.range().end;
            }
            j += old.span(i, j);
        }
    }
    out.push_str(&src[at..node.range().end]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Grid {
        serde_json::from_value(serde_json::json!({
            "rows": [["Items", ""], ["Oak & ash", "0004"], ["Pine", "=1"]],
            "header": true, "spans": [[2, 0], [1, 1], [1, 1]], "widths": [63, 37],
            "design": {
                "width": 75, "position": "center", "heading": "115E59", "striped": true, "borders": "rows",
                "padding": 6, "vertical": "center", "columns": ["", "right"], "keepRows": true
            }
        }))
        .unwrap()
    }

    #[test]
    fn a_styled_table_keeps_its_controls_after_reopening_even_with_a_merged_heading() {
        let mut grid = sample();
        let body = grid.write().unwrap();
        assert!(body.contains(r#"<w:tblW w:w="3750" w:type="pct"/><w:jc w:val="center"/>"#));
        assert!(body.contains(r#"<w:tblCellMar><w:top w:w="120" w:type="dxa"/>"#));
        assert!(body.contains(r#"<w:insideV w:val="nil"/>"#));
        assert!(body.contains(r#"<w:cantSplit/><w:tblHeader/>"#));
        assert!(body.contains(r#"<w:b/><w:color w:val="FFFFFF"/>"#));
        assert_eq!(body.matches(r#"w:fill="F1F5F9""#).count(), 2);
        assert_eq!(body.matches(r#"<w:jc w:val="right"/>"#).count(), 2);
        for width in [Some(25), Some(71), Some(100), None] {
            grid.design.width = width;
            for borders in ["", "rows", "none"] {
                grid.design.borders = borders.into();
                let src = format!(r#"<w:body xmlns:w="{W}">{}</w:body>"#, grid.write().unwrap());
                let doc = roxmltree::Document::parse(&src).unwrap();
                let node = doc.root_element().first_element_child().unwrap();
                assert_eq!(read(node, &src).unwrap(), (grid.clone(), true));
            }
        }
    }

    #[test]
    fn even_one_unrecognised_property_protects_the_original_table_layout() {
        let body = sample()
            .write()
            .unwrap()
            .replace("<w:tblPr>", r#"<w:tblPr><w:tblStyle w:val="Custom"/>"#);
        let src = format!(r#"<w:body xmlns:w="{W}">{body}</w:body>"#);
        let doc = roxmltree::Document::parse(&src).unwrap();
        let node = doc.root_element().first_element_child().unwrap();
        let (mut imported, editable) = read(node, &src).unwrap();
        assert!(editable && imported.original && imported.design.plain());
        imported.rows[1][1] = "0005".into();
        assert_eq!(
            write(&imported, Some(node), &src).unwrap(),
            body.replace("0004", "0005")
        );
        imported.design.padding = Some(4);
        assert!(write(&imported, Some(node), &src).is_err());
        imported.original = false;
        assert!(write(&imported, Some(node), &src).is_err());
    }

    #[test]
    fn invalid_sizes_or_style_values_do_not_enter_a_word_copy() {
        for invalid in [
            serde_json::json!({"width": 24}),
            serde_json::json!({"width": 101}),
            serde_json::json!({"padding": 13}),
            serde_json::json!({"vertical": "middle"}),
            serde_json::json!({"position": "outside"}),
            serde_json::json!({"borders": "custom"}),
            serde_json::json!({"columns": ["right"]}),
            serde_json::json!({"columns": ["", "<"]}),
            serde_json::json!({"heading": "\"/><w:br/>"}),
        ] {
            let mut grid = sample();
            grid.design = serde_json::from_value(invalid).unwrap();
            assert!(grid.write().is_err());
        }
    }
}
