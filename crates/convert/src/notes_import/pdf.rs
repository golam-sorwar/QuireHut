//! PDF files for a note, read in the same way as when a PDF becomes Markdown.
use crate::{
    layout::{arrange, rank, Block, Span},
    scene::{Book, Want},
    text::{quiet, written},
    words::{
        flow::{clean, too_long, Flow, BODY},
        rich::safe_link,
    },
};
use ff_core::{FfError, Result};

const PAGES: usize = 1_000;
/// Pictures of the pages that are kept at the same time.
const SHOTS: usize = 100;
const HELD: usize = 64 << 20;

pub(super) fn pdf(bytes: &[u8]) -> Result<Flow> {
    let mut book = Book::open(bytes)?;
    let mut flow = Flow::default();
    if book.len() > PAGES {
        flow.left.add("pages after page 1,000");
    }
    let mut pages = vec![];
    let (mut words, mut shots, mut held) = (0, 0, 0);
    for i in 0..book.len().min(PAGES) {
        let full = shots >= SHOTS || held >= HELD;
        if full && book.has_pictures(i) {
            flow.left.add(format!("pictures from page {} on", i + 1));
        }
        let page = arrange(book.scene(i, if full { Want::TEXT } else { Want::ALL })?);
        words += page.segs.iter().map(|s| s.text.len()).sum::<usize>();
        if words > BODY {
            return Err(too_long());
        }
        for b in &page.blocks {
            if let Block::Picture { picture, .. } = b {
                shots += 1;
                held += picture.media.data.len();
            }
        }
        pages.push(page);
    }
    let empty: Vec<String> = pages
        .iter()
        .enumerate()
        .filter(|(_, p)| p.segs.is_empty())
        .map(|(i, _)| (i + 1).to_string())
        .collect();
    if empty.len() == pages.len() {
        return Err(FfError::invalid("This PDF is a scan. Use Recognise text first."));
    }
    if !empty.is_empty() {
        let more = if empty.len() > 10 { " and others" } else { "" };
        let some = empty[..empty.len().min(10)].join(", ");
        flow.left
            .add(format!("words on pages without a text layer ({some}{more})"));
    }
    rank(&mut pages);
    let mut deep = 0;
    for b in pages.iter_mut().flat_map(|p| &mut p.blocks) {
        let item = matches!(b, Block::Item { .. });
        if let Block::Item { level, .. } = b {
            // An item that stands deeper than one step below the last one would be read as code.
            *level = (*level).min(deep);
            deep = *level + 1;
        }
        if let Block::Heading { spans, .. } | Block::Paragraph { spans, .. } | Block::Item { spans, .. } = b {
            let mut whole: Vec<Span> = vec![];
            for mut s in std::mem::take(spans) {
                s.link = s.link.take().filter(|l| safe_link(l));
                // What reads the same is one piece, or half of a sign could pass unseen.
                match whole.last_mut() {
                    Some(l) if (l.bold, l.italic, l.shift, &l.link) == (s.bold, s.italic, s.shift, &s.link) => {
                        l.text.push_str(&s.text);
                    }
                    _ => whole.push(s),
                }
            }
            *spans = whole;
        }
        if !item {
            deep = 0;
        }
    }
    let say = |s: &str| quiet(&clean(s).replace('\n', " "));
    let text = written(&pages, &say, &mut |n, p| {
        flow.picture(p.media.data.clone(), "", &format!("picture {n}")).text
    });
    flow.count(text.len())?;
    flow.apart(text)?;
    Ok(flow)
}
