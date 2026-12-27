//! Round-trip the simple table layout we can write. Keep unfamiliar layouts
//! read-only, with their original XML preserved even when neighbouring text changes.
use super::{bad, large, run, Node, Result, W};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Grid {
    pub rows: Vec<Vec<String>>,
    pub header: bool,
    pub spans: Vec<Vec<usize>>,
    pub widths: Vec<u32>,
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
        let widths: Vec<_> = if self.widths.len() == cols {
            let total: u32 = self.widths.iter().sum();
            self.widths.iter().map(|w| 9000 * w / total).collect()
        } else {
            vec![9000 / cols as u32; cols]
        };
        let mut out = String::from("<w:tbl><w:tblPr><w:tblW w:w=\"9000\" w:type=\"dxa\"/><w:tblBorders>");
        for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
            out.push_str(&format!("<w:{side} w:val=\"single\" w:sz=\"4\" w:color=\"BFCBD6\"/>"))
        }
        out.push_str("</w:tblBorders><w:tblLayout w:type=\"fixed\"/></w:tblPr><w:tblGrid>");
        for w in &widths {
            out.push_str(&format!("<w:gridCol w:w=\"{w}\"/>"))
        }
        out.push_str("</w:tblGrid>");
        for (i, row) in self.rows.iter().enumerate() {
            let heading = self.header && i == 0;
            out.push_str("<w:tr>");
            if heading {
                out.push_str("<w:trPr><w:tblHeader/></w:trPr>")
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
                    out.push_str("<w:shd w:val=\"clear\" w:fill=\"E8EFFF\"/>")
                }
                out.push_str("</w:tcPr><w:p>");
                out.push_str(&run(text, if heading { "<w:rPr><w:b/></w:rPr>" } else { "" }, false));
                out.push_str("</w:p></w:tc>");
            }
            out.push_str("</w:tr>");
        }
        out.push_str("</w:tbl>");
        Ok(out)
    }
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
    grid.check().ok()?;
    if grid.spans.iter().flatten().all(|s| *s == 1) {
        grid.spans.clear()
    }
    let mut editable = grid.write().ok()? == src[n.range()];
    if !editable {
        let widths: Vec<u32> = n
            .children()
            .filter(|v| v.has_tag_name((W, "tblGrid")))
            .flat_map(|v| v.children())
            .filter_map(|v| v.attribute((W, "w"))?.parse().ok())
            .collect();
        if widths.len() == grid.rows.first()?.len() && widths.iter().all(|w| (90..=9000).contains(w)) {
            grid.widths = widths.iter().map(|w| (w + 45) / 90).collect();
            editable = grid.write().ok()? == src[n.range()];
        }
    }
    Some((grid, editable))
}
