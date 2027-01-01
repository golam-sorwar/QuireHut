//! Whether a file is the letter that a row gives now. Only its words and fields decide, not its looks or the bytes that
//! change with the time or the version.
use crate::words::{bad, body, has, large, tree, unpack, xml, Node, MAIN, REL, RELS, W};
use ff_core::Result;

/// More headers and footers than this, or longer ones together, are not of a letter.
const EDGES: usize = 200;
const LONGEST: usize = 12 << 20;

/// The words, tabs, line ends and field codes in their order. A result such as the number of a page is left out,
/// because each program writes its own.
fn words(n: Node<'_, '_>) -> String {
    let mut out = String::new();
    // Whether the result of each open field has begun, and how many of them have.
    let (mut fields, mut results): (Vec<bool>, usize) = (vec![], 0);
    for n in n.descendants().filter(|n| n.tag_name().namespace() == Some(W)) {
        let name = n.tag_name().name();
        if name == "fldChar" {
            match n.attribute((W, "fldCharType")) {
                Some("begin") => fields.push(false),
                Some("separate") if fields.last() == Some(&false) => {
                    fields.pop();
                    fields.push(true);
                    results += 1;
                }
                Some("end") => results -= usize::from(fields.pop() == Some(true)),
                _ => {}
            }
            continue;
        }
        let mut code = |text: &str| out.push_str(&format!("\u{1}{}\u{1}", text.trim()));
        match name {
            "instrText" => code(n.text().unwrap_or_default()),
            "fldSimple" => code(n.attribute((W, "instr")).unwrap_or_default()),
            "delText" => code(n.text().unwrap_or_default()),
            "drawing" | "pict" | "object" | "footnoteReference" | "endnoteReference" => code(name),
            "p" => out.push('\n'),
            _ if results > 0 || !n.parent().is_some_and(|p| p.has_tag_name((W, "r"))) => {}
            _ if n.ancestors().any(|p| p.has_tag_name((W, "fldSimple"))) => {}
            "t" => out.push_str(n.text().unwrap_or_default()),
            "tab" => out.push('\t'),
            "br" | "cr" => out.push('\n'),
            "noBreakHyphen" => out.push('\u{2011}'),
            _ => {}
        }
    }
    out
}

fn document(bytes: &[u8]) -> Result<Vec<String>> {
    let parts = unpack(bytes)?;
    let raw = xml(&parts, MAIN)?;
    if raw.len() > 2 * LONGEST {
        return Err(large());
    }
    let doc = tree(raw)?;
    let body = body(&doc)?;
    let links = has(&parts, RELS)
        .then(|| xml(&parts, RELS).and_then(tree))
        .transpose()?;
    let (mut edges, mut room) = (vec![], LONGEST);
    for n in body
        .descendants()
        .filter(|n| n.has_tag_name((W, "headerReference")) || n.has_tag_name((W, "footerReference")))
    {
        if edges.len() >= EDGES {
            return Err(large());
        }
        let target = links.as_ref().and_then(|links| {
            let mut all = links.root_element().children();
            all.find(|r| r.attribute("Id").is_some() && r.attribute("Id") == n.attribute((REL, "id")))?
                .attribute("Target")
        });
        let name = target.ok_or_else(bad)?.trim_start_matches("/word/");
        let raw = xml(&parts, &format!("word/{name}"))?;
        room = room.checked_sub(raw.len()).ok_or_else(large)?;
        let edge = tree(raw)?;
        let kind = n.attribute((W, "type")).unwrap_or("default");
        edges.push(format!("{} {kind}{}", n.tag_name().name(), words(edge.root_element())));
    }
    // Every program lists them in an order of its own.
    edges.sort_unstable();
    edges.push(words(body));
    Ok(edges)
}

fn pages(bytes: &[u8]) -> Result<Vec<String>> {
    let view = ff_pdf::Pdfium::get()?.open(bytes.to_vec(), None)?;
    let mut out = vec![];
    for page in 0..view.pages {
        out.extend(view.text(page)?.plain().split_whitespace().map(str::to_owned));
    }
    // One empty box stands for every character that no font has, so two names could look the same.
    if out.is_empty() || out.iter().any(|w| w.contains('\u{FFFD}')) {
        return Err(bad());
    }
    Ok(out)
}

/// Nobody can say whether it is the letter.
pub(super) const UNSURE: &str = "The file with this name could not be checked as this letter. It stays as it is.";
/// Why the file that is there does not count as the letter that was made just now. Nothing when it is that letter.
pub(super) fn problem(format: &str, made: &[u8], there: &[u8]) -> Option<&'static str> {
    let read = if format == "pdf" { pages } else { document };
    match (read(made), read(there)) {
        (Ok(now), Ok(then)) if now == then => None,
        (Ok(_), Ok(_)) => {
            Some("Another letter already has this name, or this one was changed since. The file stays as it is.")
        }
        _ => Some(UNSURE),
    }
}
