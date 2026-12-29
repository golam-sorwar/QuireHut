//! Collects what a file says on its way into a note. Nothing of the file is Markdown until it leaves here, and
//! only what the readers name as a link, a picture or a table becomes one.
use super::{
    lists::List,
    marked,
    rich::{safe_link, Piece},
    written, Block, FfError, Result,
};

/// A note holds 2 MiB of text. Reading stops there, whatever else the file has.
pub(crate) const BODY: usize = 2 << 20;
/// Pictures that wait for their note, together.
const HELD: usize = 64 << 20;
/// What a person can still read in a note.
const ROWS: usize = 1_000;
const COLUMNS: usize = 50;
/// Letters that no program uses stand for pictures and for finished Markdown until the text around them is ready.
const SHOTS: std::ops::Range<u32> = 0xF0000..0xF0400;
const RAWS: std::ops::Range<u32> = 0xF1000..0xFFF00;

pub(crate) fn too_long() -> FfError {
    FfError::invalid("This file has more text than a note can hold. Split it into smaller files first.")
}
/// Words of the file without the letters above and without signs that steer a device.
pub(crate) fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\u{FFFC}' | '\u{FEFF}' | '\u{F0000}'..='\u{FFFFF}'))
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}
/// Which picture a letter stands for.
pub(crate) fn shot(c: char) -> Option<usize> {
    let c = u32::from(c);
    SHOTS.contains(&c).then(|| (c - SHOTS.start) as usize)
}

/// Parts of a file that a note doesn't get, each named once.
#[derive(Debug, Default)]
pub(crate) struct Left {
    names: Vec<String>,
    more: usize,
}
impl Left {
    pub fn add(&mut self, what: impl Into<String>) {
        let what = what.into();
        if self.names.contains(&what) {
            return;
        }
        if self.names.len() < 12 {
            self.names.push(what);
        } else {
            self.more += 1;
        }
    }
    pub fn said(&self) -> Option<String> {
        let more = (self.more > 0).then(|| format!("{} other parts", self.more));
        let all: Vec<&str> = self.names.iter().map(String::as_str).chain(more.as_deref()).collect();
        let (last, first) = all.split_last()?;
        Some(if first.is_empty() {
            format!("Left out {last}.")
        } else {
            format!("Left out {} and {last}.", first.join(", "))
        })
    }
}

/// A picture of the file with what it shows and the name of its part.
#[derive(Debug, Default)]
pub(crate) struct Shot {
    pub data: Vec<u8>,
    pub label: String,
    pub name: String,
}
#[derive(Default)]
pub(crate) struct Flow {
    blocks: Vec<Block>,
    raws: Vec<String>,
    pub shots: Vec<Shot>,
    pub left: Left,
    size: usize,
}
impl Flow {
    /// Counts text before it is kept, so that repeated parts of a small file can't fill the memory.
    pub fn count(&mut self, bytes: usize) -> Result<()> {
        self.size = self.size.saturating_add(bytes);
        if self.size > BODY {
            return Err(too_long());
        }
        Ok(())
    }
    /// Adds words, with their link when it leads to a web page or a mail address.
    pub fn say(&mut self, to: &mut Vec<Piece>, piece: Piece) -> Result<()> {
        let link = piece.link.filter(|l| safe_link(l));
        let footnote = piece.footnote.map(|n| clean(&n));
        let extra = link.as_ref().map_or(0, String::len) + footnote.as_ref().map_or(0, String::len);
        self.count(piece.text.len() + extra + 1)?;
        to.push(Piece {
            text: clean(&piece.text),
            link,
            footnote,
            ..piece
        });
        Ok(())
    }
    /// Keeps a picture and gives the piece that stands for it.
    pub fn picture(&mut self, data: Vec<u8>, label: &str, name: &str) -> Piece {
        let words = clean(label).split_whitespace().collect::<Vec<_>>().join(" ");
        let words: String = words.chars().take(160).collect();
        let Some(c) = char::from_u32(SHOTS.start + self.shots.len() as u32).filter(|c| shot(*c).is_some()) else {
            self.left.add("more than 1,000 pictures");
            return Piece::default();
        };
        let held: usize = self.shots.iter().map(|s| s.data.len()).sum();
        self.shots.push(Shot {
            data: if held + data.len() > HELD { vec![] } else { data },
            label: crate::text::quiet(&words),
            name: name.to_owned(),
        });
        Piece {
            text: c.into(),
            ..Default::default()
        }
    }
    /// Finished Markdown inside a line.
    pub fn ready(&mut self, text: String) -> Option<Piece> {
        let c = RAWS.start + u32::try_from(self.raws.len()).ok()?;
        let c = char::from_u32(c).filter(|_| RAWS.contains(&c))?;
        self.raws.push(text);
        Some(Piece {
            text: c.into(),
            ..Default::default()
        })
    }
    /// Finished Markdown on lines of its own.
    pub fn apart(&mut self, text: String) -> Result<()> {
        if !text.trim().is_empty() {
            let piece = self.ready(text.trim_end().to_owned()).ok_or_else(too_long)?;
            self.push(vec![piece], None, None);
        }
        Ok(())
    }
    pub fn push(&mut self, runs: Vec<Piece>, heading: Option<u8>, list: Option<List>) {
        if runs.iter().any(|r| !r.text.trim().is_empty() || r.footnote.is_some()) {
            self.blocks.push(Block {
                runs,
                heading,
                list,
                ..Default::default()
            });
        }
    }
    pub fn len(&self) -> usize {
        self.blocks.len()
    }
    /// Adds a line to the last block when that is still block `at`.
    pub fn more(&mut self, at: usize, runs: &[Piece]) -> bool {
        if at != self.len() {
            return false;
        }
        let Some(block) = self.blocks.last_mut() else {
            return false;
        };
        block.runs.push(Piece {
            text: "\n".into(),
            ..Default::default()
        });
        block.runs.extend_from_slice(runs);
        true
    }
    /// Pieces as one line, for a cell.
    pub fn line(&mut self, runs: Vec<Piece>) -> String {
        let runs = runs
            .into_iter()
            .map(|r| Piece {
                text: match &r.footnote {
                    Some(note) => format!("{} ({note})", r.text),
                    None => r.text,
                },
                footnote: None,
                ..r
            })
            .collect();
        let block = Block {
            runs,
            ..Default::default()
        };
        marked(&block, "note", &mut vec![]).trim().replace('\n', " ")
    }
    /// A table whose cells are lines from above.
    pub fn table(&mut self, mut rows: Vec<Vec<String>>) -> Result<()> {
        if rows.len() > ROWS {
            rows.truncate(ROWS);
            self.left.add("table rows after row 1,000");
        }
        for row in &mut rows {
            if row.len() > COLUMNS {
                row.truncate(COLUMNS);
                self.left.add("table columns after column 50");
            }
        }
        let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
        self.count(rows.len() * wide * 3)?;
        if rows.iter().flatten().any(|c| !c.is_empty()) {
            self.apart(crate::text::grid(&rows))?;
        }
        Ok(())
    }
    /// A part of its own, such as a quote. It shares the pictures and the room.
    pub fn begin(&mut self) -> Self {
        let inner = Self {
            shots: std::mem::take(&mut self.shots),
            left: std::mem::take(&mut self.left),
            size: self.size,
            ..Default::default()
        };
        std::mem::replace(self, inner)
    }
    /// Ends the part and gives its Markdown.
    pub fn end(&mut self, mut outer: Self) -> Result<String> {
        let text = self.text()?;
        outer.shots = std::mem::take(&mut self.shots);
        outer.left = std::mem::take(&mut self.left);
        outer.size = self.size;
        *self = outer;
        Ok(text)
    }
    pub fn text(&mut self) -> Result<String> {
        let text = written(&self.blocks, "note")?;
        let mut out = String::with_capacity(text.len());
        self.fill(&text, &mut out);
        Ok(out.trim_end().to_owned())
    }
    /// Puts finished Markdown in its place. Each stands in one place only, so this comes to an end.
    fn fill(&mut self, text: &str, out: &mut String) {
        for c in text.chars() {
            let at = Some(u32::from(c)).filter(|c| RAWS.contains(c));
            match at.and_then(|c| self.raws.get_mut((c - RAWS.start) as usize)) {
                Some(raw) => {
                    let raw = std::mem::take(raw);
                    self.fill(&raw, out);
                }
                None => out.push(c),
            }
        }
    }
}
