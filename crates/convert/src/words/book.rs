//! What holds for all pages of a document: their colour and the way they are printed and bound.
use super::{append, bad, has, rels, set, tree, xml, Node, Parts, Result, HEAD, REL, RELS, TYPES, W};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Book {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Left and right margins change sides on every second page.
    pub mirrored: bool,
    /// Pages with an even number have a header and a footer of their own.
    pub even_pages: bool,
}
const SETTINGS: &str = "word/settings.xml";
/// The settings that stand before the ones written here. Word refuses another order.
const ORDER: [&str; 45] = [
    "writeProtection",
    "view",
    "zoom",
    "removePersonalInformation",
    "removeDateAndTime",
    "doNotDisplayPageBoundaries",
    "displayBackgroundShape",
    "printPostScriptOverText",
    "printFractionalCharacterWidth",
    "printFormsData",
    "embedTrueTypeFonts",
    "embedSystemFonts",
    "saveSubsetFonts",
    "saveFormsData",
    "mirrorMargins",
    "alignBordersAndEdges",
    "bordersDoNotSurroundHeader",
    "bordersDoNotSurroundFooter",
    "gutterAtTop",
    "hideSpellingErrors",
    "hideGrammaticalErrors",
    "activeWritingStyle",
    "proofState",
    "formsDesign",
    "attachedTemplate",
    "linkStyles",
    "stylePaneFormatFilter",
    "stylePaneSortMethod",
    "documentType",
    "mailMerge",
    "revisionView",
    "trackRevisions",
    "doNotTrackMoves",
    "doNotTrackFormatting",
    "documentProtection",
    "autoFormatOverride",
    "styleLockTheme",
    "styleLockQFSet",
    "defaultTabStop",
    "autoHyphenation",
    "consecutiveHyphenLimit",
    "hyphenationZone",
    "doNotHyphenateCaps",
    "showEnvelope",
    "evenAndOddHeaders",
];
/// These stand between the last two of the list.
const BETWEEN: [&str; 3] = ["summaryLength", "clickAndTypeStyle", "defaultTableStyle"];

fn yes(n: Node<'_, '_>) -> bool {
    !matches!(n.attribute((W, "val")), Some("false" | "off" | "0"))
}
fn hex(s: &str) -> bool {
    s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit())
}
pub(super) fn read(parts: &Parts, root: Node<'_, '_>) -> Result<Book> {
    let mut book = Book::default();
    if has(parts, SETTINGS) {
        let doc = tree(xml(parts, SETTINGS)?)?;
        let on = |name: &str| {
            doc.root_element()
                .children()
                .any(|n| n.has_tag_name((W, name)) && yes(n))
        };
        book.mirrored = on("mirrorMargins");
        book.even_pages = on("evenAndOddHeaders");
        if on("displayBackgroundShape") {
            book.color = root
                .children()
                .find(|n| n.has_tag_name((W, "background")))
                .and_then(|n| n.attribute((W, "color")))
                .filter(|c| hex(c))
                .map(str::to_uppercase);
        }
    }
    Ok(book)
}
/// Changes the settings and gives the document with its new colour.
pub(super) fn write(parts: &mut Parts, main: String, book: &Book) -> Result<String> {
    let doc = tree(&main)?;
    let root = doc.root_element();
    let old = read(parts, root)?;
    if *book == old {
        return Ok(main);
    }
    if book.color.as_deref().is_some_and(|c| !hex(c)) {
        return Err(bad());
    }
    for (name, now, was) in [
        ("displayBackgroundShape", book.color.is_some(), old.color.is_some()),
        ("mirrorMargins", book.mirrored, old.mirrored),
        ("evenAndOddHeaders", book.even_pages, old.even_pages),
    ] {
        if now != was {
            switch(parts, name, now)?;
        }
    }
    if book.color == old.color {
        return Ok(main);
    }
    let new = book
        .color
        .as_ref()
        .map_or(String::new(), |c| format!("<w:background w:color=\"{c}\"/>"));
    let range = match root.children().find(|n| n.has_tag_name((W, "background"))) {
        Some(n) => n.range(),
        None => {
            let at = root.first_element_child().ok_or_else(bad)?.range().start;
            at..at
        }
    };
    Ok(format!("{}{new}{}", &main[..range.start], &main[range.end..]))
}
fn switch(parts: &mut Parts, name: &str, on: bool) -> Result<()> {
    if !has(parts, SETTINGS) {
        if !has(parts, RELS) {
            set(parts, RELS, rels(&[]));
        }
        if xml(parts, RELS)?.contains("\"rSettings\"") || xml(parts, TYPES)?.contains("/word/settings.xml") {
            return Err(bad());
        }
        append(
            parts,
            RELS,
            "Relationships",
            &format!(r#"<Relationship Id="rSettings" Type="{REL}/settings" Target="settings.xml"/>"#),
        )?;
        append(
            parts,
            TYPES,
            "Types",
            r#"<Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>"#,
        )?;
        set(
            parts,
            SETTINGS,
            format!(r#"{HEAD}<w:settings xmlns:w="{W}"></w:settings>"#),
        );
    }
    let raw = xml(parts, SETTINGS)?;
    let doc = tree(raw)?;
    let root = doc.root_element();
    if root.lookup_namespace_uri(Some("w")) != Some(W) {
        return Err(bad());
    }
    let new = if on { format!("<w:{name}/>") } else { String::new() };
    let result = if let Some(n) = root.children().find(|n| n.has_tag_name((W, name))) {
        format!("{}{new}{}", &raw[..n.range().start], &raw[n.range().end..])
    } else {
        let place = ORDER.iter().position(|n| *n == name).ok_or_else(bad)?;
        let before = |n: &Node<'_, '_>| {
            let tag = n.tag_name().name();
            ORDER[..place].contains(&tag) || name == "evenAndOddHeaders" && BETWEEN.contains(&tag)
        };
        let last = root.children().rfind(|n| n.is_element() && before(n));
        let own = &raw[root.range()];
        if own.ends_with("/>") {
            let end = root.range().end;
            format!("{}>{new}</w:settings>{}", &raw[..end - 2], &raw[end..])
        } else {
            let at = last.map_or_else(
                || own.find('>').map(|i| root.range().start + i + 1),
                |n| Some(n.range().end),
            );
            let at = at.ok_or_else(bad)?;
            format!("{}{new}{}", &raw[..at], &raw[at..])
        }
    };
    tree(&result)?;
    set(parts, SETTINGS, result);
    Ok(())
}
