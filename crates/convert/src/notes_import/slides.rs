//! Presentations for a note: the title of each slide, its words, tables and pictures in the order of the file.
use crate::{
    builtin::{
        docx::math,
        pack::{on, tree, El, Pack, Rels, Step},
    },
    words::{flow::Flow, format::Appearance, lists::List, rich::Piece},
};
use ff_core::{FfError, Result};
use std::collections::HashSet;

const SLIDES: usize = 2_000;
/// Longest text of one slide, with its marks.
const SLIDE: usize = 12 << 20;

struct Reader<'p, 'b> {
    pack: &'p mut Pack<'b>,
    flow: Flow,
    rels: Rels,
    /// Numbered lists so far, so that each one counts for itself.
    numbered: u32,
}

pub(super) fn slides(bytes: &[u8]) -> Result<Flow> {
    let missing = || FfError::damaged("the presentation has no list of slides");
    let mut pack = Pack::open(bytes)?;
    let main = pack
        .rels("")
        .into_values()
        .find(|r| r.kind == "officeDocument" && !r.outside)
        .map_or("ppt/presentation.xml".to_owned(), |r| r.target);
    let text = pack.text(&main).ok_or_else(missing)?;
    let doc = tree(&text)?;
    let list = doc.root_element().kid("sldIdLst").ok_or_else(missing)?;
    let rels = pack.rels(&main);
    let mut r = Reader {
        pack: &mut pack,
        flow: Flow::default(),
        rels: Rels::new(),
        numbered: 0,
    };
    let mut seen = HashSet::new();
    for (i, id) in list.kids("sldId").enumerate() {
        if i >= SLIDES {
            r.flow.left.add("slides after slide 2,000");
            break;
        }
        // The same slide twice would let a small file ask for the same work again and again.
        let part = id.rel("id").and_then(|id| rels.get(id)).filter(|p| !p.outside);
        let Some(part) = part.map(|p| p.target.clone()).filter(|p| seen.insert(p.clone())) else {
            continue;
        };
        let Some(text) = r.pack.text(&part) else {
            r.flow.left.add(format!("slide {}, which is damaged", i + 1));
            continue;
        };
        if text.len() > SLIDE {
            r.flow.left.add(format!("slide {}, which is too large", i + 1));
            continue;
        }
        let doc = tree(&text)?;
        if doc.root_element().at("show").is_some_and(|s| !on(s)) {
            r.flow.left.add("hidden slides");
            continue;
        }
        r.rels = r.pack.rels(&part);
        r.slide(doc.root_element(), i + 1)?;
    }
    Ok(r.flow)
}

fn place<'a, 'i>(shape: El<'a, 'i>) -> Option<El<'a, 'i>> {
    shape.path("nvSpPr/nvPr/ph").or_else(|| shape.path("nvPicPr/nvPr/ph"))
}
fn is_title(shape: El) -> bool {
    place(shape).is_some_and(|p| matches!(p.at("type"), Some("title" | "ctrTitle")))
}

impl Reader<'_, '_> {
    fn slide(&mut self, slide: El, number: usize) -> Result<()> {
        let Some(shapes) = slide.path("cSld/spTree") else {
            return Ok(());
        };
        let mut title = vec![];
        if let Some(body) = shapes.kids("sp").find(|s| is_title(*s)).and_then(|s| s.kid("txBody")) {
            for p in body.kids("p") {
                if !title.is_empty() {
                    title.push(space());
                }
                self.runs(p, &mut title)?;
            }
        }
        if title.iter().all(|t| t.text.trim().is_empty()) {
            title = vec![Piece {
                text: format!("Slide {number}"),
                ..Default::default()
            }];
        }
        self.flow.push(title, Some(2), None);
        self.shapes(shapes)?;
        let notes = self
            .rels
            .values()
            .find(|r| r.kind == "notesSlide" && !r.outside)
            .map(|r| r.target.clone());
        let said = notes.and_then(|n| self.pack.text(&n)).is_some_and(|text| {
            tree(&text).is_ok_and(|d| {
                let mut shapes = d.descendants().filter(|n| n.is("sp"));
                shapes.any(|s| {
                    place(s).is_some_and(|p| p.at("type") == Some("body"))
                        && s.descendants().any(|t| t.is("t") && !t.words().trim().is_empty())
                })
            })
        });
        if said {
            self.flow.left.add("speaker notes");
        }
        if self
            .rels
            .values()
            .any(|r| r.kind.to_ascii_lowercase().ends_with("comments") || r.kind == "comment")
        {
            self.flow.left.add("comments");
        }
        Ok(())
    }
    fn shapes(&mut self, parent: El) -> Result<()> {
        for n in parent.children().filter(|n| n.is_element()) {
            let about = n.children().find_map(|c| c.kid("cNvPr"));
            if about.and_then(|a| a.at("hidden")).is_some_and(on) {
                self.flow.left.add("hidden shapes");
                continue;
            }
            match n.tag_name().name() {
                "grpSp" => self.shapes(n)?,
                "AlternateContent" => {
                    if let Some(n) = n.kid("Fallback").or_else(|| n.kid("Choice")) {
                        self.shapes(n)?;
                    }
                }
                "sp" if !is_title(n) => self.text(n)?,
                "pic" => {
                    let fill = n.path("blipFill/blip");
                    let part = fill.and_then(|b| b.rel("embed")).and_then(|id| self.rels.get(id));
                    let Some(part) = part.filter(|p| !p.outside).map(|p| p.target.clone()) else {
                        self.flow.left.add("pictures that are not in the file");
                        continue;
                    };
                    let data = self.pack.bytes(&part).unwrap_or_default();
                    let label = about.and_then(|a| a.at("descr")).unwrap_or("");
                    let piece = self.flow.picture(data, label, &part);
                    self.flow.push(vec![piece], None, None);
                }
                "graphicFrame" => match n.path("graphic/graphicData") {
                    Some(d) if d.kid("tbl").is_some() => self.table(d)?,
                    Some(d) if d.kid("chart").is_some() => self.flow.left.add("charts"),
                    Some(d) if d.kid("relIds").is_some() => self.flow.left.add("diagrams"),
                    _ => self.flow.left.add("embedded objects"),
                },
                _ => {}
            }
        }
        Ok(())
    }
    fn text(&mut self, shape: El) -> Result<()> {
        let kind = place(shape).map(|p| p.at("type").unwrap_or("obj"));
        if matches!(kind, Some("dt" | "ftr" | "sldNum" | "hdr")) {
            return Ok(());
        }
        // The large field of a slide has bullets unless it says otherwise. A text box has none.
        let field = matches!(kind, Some("obj" | "body"));
        self.numbered += 1;
        for p in shape.kid("txBody").into_iter().flat_map(|b| b.kids("p")) {
            let own = p.kid("pPr");
            let has = |name| own.is_some_and(|o| o.kid(name).is_some());
            let counted = has("buAutoNum");
            let list = (counted || has("buChar") || has("buBlip") || field && !has("buNone")).then(|| List {
                kind: if counted { "number" } else { "bullet" }.into(),
                level: own.and_then(|o| o.whole("lvl")).unwrap_or(0).clamp(0, 8) as u8,
                id: counted.then_some(self.numbered),
            });
            let mut runs = vec![];
            self.runs(p, &mut runs)?;
            self.flow.push(runs, None, list);
        }
        Ok(())
    }
    fn runs(&mut self, p: El, out: &mut Vec<Piece>) -> Result<()> {
        for n in p.children().filter(|n| n.is_element()) {
            match n.tag_name().name() {
                "r" => {
                    let own = n.kid("rPr");
                    let set = |name: &str| own.and_then(|o| o.at(name)).map(on);
                    let raised = own.and_then(|o| o.number("baseline")).unwrap_or(0.0);
                    let link = own.and_then(|o| o.kid("hlinkClick")).and_then(|h| h.rel("id"));
                    let link = link
                        .and_then(|id| self.rels.get(id))
                        .filter(|r| r.outside && r.kind == "hyperlink");
                    let piece = Piece {
                        text: n.kid("t").map(|t| t.words()).unwrap_or_default(),
                        link: link.map(|r| r.target.clone()),
                        format: Some(Appearance {
                            bold: set("b"),
                            italic: set("i"),
                            strike: own.and_then(|o| o.at("strike")).map(|s| s != "noStrike"),
                            position: match raised {
                                v if v > 0.0 => Some("superscript".into()),
                                v if v < 0.0 => Some("subscript".into()),
                                _ => None,
                            },
                            ..Default::default()
                        }),
                        ..Default::default()
                    };
                    self.flow.say(out, piece)?;
                }
                "br" => out.push(Piece {
                    text: "\n".into(),
                    ..Default::default()
                }),
                "fld" if n.at("type") != Some("slidenum") => {
                    let text = n.kid("t").map(|t| t.words()).unwrap_or_default();
                    self.flow.say(
                        out,
                        Piece {
                            text,
                            ..Default::default()
                        },
                    )?;
                }
                "AlternateContent" => {
                    if let Some(sum) = n.descendants().find(|d| d.is("oMath")) {
                        let text = math(sum, 0);
                        self.flow.say(
                            out,
                            Piece {
                                text,
                                ..Default::default()
                            },
                        )?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn table(&mut self, data: El) -> Result<()> {
        let mut grid = vec![];
        for r in data.kid("tbl").into_iter().flat_map(|t| t.kids("tr")) {
            let mut row = vec![];
            for c in r.kids("tc") {
                let mut runs = vec![];
                let covered = c.at("hMerge").is_some_and(on) || c.at("vMerge").is_some_and(on);
                for p in c
                    .kid("txBody")
                    .filter(|_| !covered)
                    .into_iter()
                    .flat_map(|b| b.kids("p"))
                {
                    if !runs.is_empty() {
                        runs.push(space());
                    }
                    self.runs(p, &mut runs)?;
                }
                row.push(self.flow.line(runs));
            }
            self.flow.count(row.len())?;
            grid.push(row);
        }
        self.flow.table(grid)
    }
}
fn space() -> Piece {
    Piece {
        text: " ".into(),
        ..Default::default()
    }
}
