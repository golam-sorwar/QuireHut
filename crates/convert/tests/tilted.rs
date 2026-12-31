//! Scans that lay at a slight angle: their recognised words are read line by line, as on a straight sheet.
use ff_convert::{layout, tables, text};
use ff_core::{Area, OcrPage, OcrWord, TableOptions};
use ff_pdf::{
    doc::{add_named, name},
    draw::Canvas,
    layer::{Layer, Run},
    pages, Doc,
};

const ANGLES: [f32; 9] = [0.0, 0.3, 0.6, 0.9, 1.2, 2.0, 3.0, -0.6, -3.0];

/// A word where it stands on the straight sheet: left end of its baseline, size and width.
#[derive(Clone)]
struct Print {
    text: String,
    x: f32,
    y: f32,
    size: f32,
    line: u32,
}
impl Print {
    fn wide(&self) -> f32 {
        self.text.chars().count() as f32 * self.size * 0.5
    }
    /// Where a point beside or above the start of the word is when the sheet lies at an angle.
    fn at(&self, dx: f32, dy: f32, angle: f32) -> (f32, f32) {
        let (sin, cos) = angle.to_radians().sin_cos();
        let (x, y) = (self.x + dx - 297.5, self.y + dy - 421.0);
        (297.5 + x * cos - y * sin, 421.0 + x * sin + y * cos)
    }
    /// The upright box around the ink, which is all that recognition tells.
    fn ink(&self, angle: f32) -> Area {
        let has = |set: &str| self.text.contains(|c| set.contains(c));
        let up = if has("ל") {
            0.75
        } else if has("bdfhkltij%") || self.text.contains(|c: char| c.is_ascii_digit() || c.is_uppercase()) {
            0.72
        } else if self.text.is_ascii() {
            0.52
        } else {
            0.6
        };
        let low = if has("gjpqyךןףץק") { 0.21 } else { 0.0 };
        let (x, w, s) = (0.0, self.wide(), self.size);
        let p = [(x, -up * s), (x + w, -up * s), (x, low * s), (x + w, low * s)].map(|(dx, dy)| self.at(dx, dy, angle));
        let least = |f: fn(&(f32, f32)) -> f32| p.iter().map(f).fold(f32::MAX, f32::min);
        let most = |f: fn(&(f32, f32)) -> f32| p.iter().map(f).fold(f32::MIN, f32::max);
        let (l, t) = (least(|p| p.0), least(|p| p.1));
        Area {
            x: l,
            y: t,
            w: most(|p| p.0) - l,
            h: most(|p| p.1) - t,
        }
    }
}
const WORDS: [&str; 23] = [
    "The",
    "committee",
    "saw",
    "a",
    "budget",
    "for",
    "coming",
    "year",
    "and",
    "agreed",
    "on",
    "spending",
    "less",
    "money",
    "than",
    "before",
    "so",
    "travel",
    "is",
    "reduced",
    "by",
    "one",
    "third",
];
const TABLE: [[&str; 4]; 5] = [
    ["Department", "2024", "2025", "Change"],
    ["Science", "12,400.50", "13,100.00", "5.6%"],
    ["Languages", "8,200.00", "7,900.25", "3.7%"],
    ["Sports", "3,150.75", "3,150.75", "0.0%"],
    ["Total", "23,751.25", "24,151.00", "1.7%"],
];
/// Two paragraphs with a heading and a table between them. Every word of a paragraph has its number.
fn sheet() -> Vec<Print> {
    let (mut out, mut n, mut line) = (vec![], 0, 0);
    let mut put = |text: &str, x: f32, y: f32, size: f32, line: u32| {
        let p = Print {
            text: text.into(),
            x,
            y,
            size,
            line,
        };
        let end = x + p.wide();
        out.push(p);
        end
    };
    let mut paragraph = |put: &mut dyn FnMut(&str, f32, f32, f32, u32) -> f32, top: f32, line: &mut u32| {
        for l in 0..9 {
            let mut x = 60.0;
            let end = if l == 8 { 240.0 } else { 520.0 };
            while x < end {
                x = put(
                    &format!("{}{n}", WORDS[n * 7 % 23]),
                    x,
                    top + 12.0 * l as f32,
                    10.0,
                    *line,
                ) + 3.0;
                n += 1;
            }
            *line += 1;
        }
    };
    paragraph(&mut put, 100.0, &mut line);
    let x = put("Section", 60.0, 240.0, 14.0, line);
    put("Costs", x + 4.0, 240.0, 14.0, line);
    line += 1;
    for (r, row) in TABLE.iter().enumerate() {
        for (c, t) in row.iter().enumerate() {
            let left = [60.0, 180.0, 270.0, 360.0][c];
            let x = if c == 0 {
                left
            } else {
                left + 60.0 - 5.0 * t.len() as f32
            };
            put(t, x, 268.0 + 18.0 * r as f32, 10.0, line);
        }
        line += 1;
    }
    paragraph(&mut put, 390.0, &mut line);
    out
}
fn read(words: &[Print], angle: f32) -> OcrPage {
    OcrPage {
        width: 595.0,
        height: 842.0,
        words: words
            .iter()
            .map(|w| OcrWord {
                text: w.text.clone(),
                area: w.ink(angle),
                confidence: 90.0,
                line: w.line,
                block: 0,
                space: true,
                turn: None,
            })
            .collect(),
        ..Default::default()
    }
}
fn paper() -> Doc {
    let mut d = Doc::blank();
    let p = pages::blank_page(&mut d, 595.0, 842.0, None).unwrap();
    d.set_pages(&[p]).unwrap();
    d
}
/// The page as this app writes it, with an upright box for every word.
fn layered(words: &[Print], angle: f32) -> Doc {
    let mut d = paper();
    let runs: Vec<Run> = words
        .iter()
        .map(|w| Run {
            text: w.text.clone(),
            area: w.ink(angle),
            rtl: w.text.contains(|c| ('\u{590}'..'\u{600}').contains(&c)),
            turn: 0,
            space: true,
        })
        .collect();
    let mut l = Layer::default();
    let id = d.page_ids()[0];
    assert!(l.add(&mut d, id, &runs).unwrap().iter().all(|ok| *ok));
    l.finish(&mut d).unwrap();
    d
}
/// The page as other programs write it, with letters that stand at the angle. `mode` 3 is invisible.
fn written(d: &mut Doc, words: &[Print], angle: f32, mode: u8) {
    let mut c = Canvas {
        ops: format!("{mode} Tr\n"),
        ..Default::default()
    };
    let font = [
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Courier")),
    ];
    let f = add_named(
        &mut c.fonts,
        "F",
        lopdf::Object::Dictionary(lopdf::Dictionary::from_iter(font)),
    );
    let (sin, cos) = angle.to_radians().sin_cos();
    for w in words {
        let (x, y) = w.at(0.0, 0.0, angle);
        // Courier is 0.6 wide.
        c.ops += &format!(
            "BT /{f} {} Tf 83.333 Tz {cos} {} {sin} {cos} {x} {} Tm ({}) Tj ET\n",
            w.size,
            -sin,
            842.0 - y,
            w.text
        );
    }
    let id = d.page_ids()[0];
    c.place(d, id, false).unwrap();
}
fn arranged(d: &mut Doc) -> Vec<layout::PageLayout> {
    layout::pages(&d.save().unwrap()).unwrap()
}
fn words(p: &[layout::PageLayout]) -> Vec<String> {
    text::plain(p).split_whitespace().map(str::to_owned).collect()
}
fn straight(p: &[Print]) -> Vec<String> {
    p.iter().map(|w| w.text.clone()).collect()
}
fn one_table(p: &[layout::PageLayout], what: &str) {
    let t = tables::collect(p, &TableOptions::default());
    let rows: Vec<_> = t.iter().map(tables::rows).collect();
    assert_eq!(rows, [TABLE.map(|r| r.map(str::to_owned).to_vec()).to_vec()], "{what}");
    assert!(
        !t[0].notes.iter().any(|n| n.contains("add up")),
        "{what}: {:?}",
        t[0].notes
    );
}

#[test]
fn tilted_scans_keep_the_order_of_their_words() {
    let s = sheet();
    for angle in ANGLES {
        let mut visible = paper();
        written(&mut visible, &s, angle, 0);
        let mut hidden = paper();
        written(&mut hidden, &s, angle, 3);
        for (what, mut d) in [("own", layered(&s, angle)), ("seen", visible), ("hidden", hidden)] {
            let p = arranged(&mut d);
            assert_eq!(words(&p), straight(&s), "{what} at {angle}");
            one_table(&p, &format!("{what} at {angle}"));
            // The paragraphs are whole and the heading stands out.
            let kinds: Vec<&str> = p[0]
                .blocks
                .iter()
                .map(|b| match b {
                    layout::Block::Heading { .. } => "heading",
                    layout::Block::Table { .. } => "table",
                    _ => "text",
                })
                .collect();
            assert_eq!(kinds, ["text", "heading", "table", "text"], "{what} at {angle}");
        }
        let p = [layout::recognised(&read(&s, angle))];
        assert_eq!(words(&p), straight(&s), "recognised at {angle}");
    }
}

#[test]
fn tilted_lines_from_the_right_are_read_from_the_right() {
    let hebrew: Vec<char> = ('\u{5D0}'..='\u{5EA}').collect();
    let mut s = vec![];
    for line in 0..14u32 {
        let mut right = 535.0;
        for n in 0..10usize {
            let k = line as usize * 10 + n;
            let text: String = (0..3 + k * 5 % 4)
                .map(|i| hebrew[(k * 11 + i * (1 + k / 27)) % 27])
                .collect();
            let mut p = Print {
                text,
                x: 0.0,
                y: 100.0 + 20.0 * line as f32,
                size: 12.0,
                line,
            };
            p.x = right - p.wide();
            right = p.x - 4.0;
            s.push(p);
        }
    }
    for angle in ANGLES {
        assert_eq!(words(&arranged(&mut layered(&s, angle))), straight(&s), "{angle}");
        assert_eq!(words(&[layout::recognised(&read(&s, angle))]), straight(&s), "{angle}");
    }
}

#[test]
fn lines_whose_words_share_one_box_are_not_turned() {
    // Recognition gives the words of a nearly level line the height of the whole line.
    let (mut two, mut n) = (vec![], 0);
    for l in 0..90u32 {
        let (left, top) = if l < 45 { (55.0, 100.0) } else { (320.0, 104.0) };
        let mut x = left;
        while x < left + if l % 6 == 5 { 90.0 } else { 180.0 } {
            two.push(Print {
                text: format!("{}{n}", WORDS[n * 7 % 23]),
                x,
                y: top + 12.0 * (l % 45) as f32,
                size: 10.0,
                line: l,
            });
            x += two[n].wide() + 3.0;
            n += 1;
        }
    }
    let one = sheet();
    let all = [0.0, 0.2, 0.3, 0.6, -0.9].map(|a| (&one, a));
    for (s, angle) in all.into_iter().chain([0.0, 0.3, 0.6, -1.2].map(|a| (&two, a))) {
        let mut p = read(s, angle);
        for line in 0..=s.last().unwrap().line {
            let of = |w: &&mut OcrWord| w.line == line;
            let (top, low) = p
                .words
                .iter_mut()
                .filter(of)
                .fold((f32::MAX, 0.0f32), |a, w| (a.0.min(w.area.y), a.1.max(w.area.bottom())));
            for w in p.words.iter_mut().filter(of) {
                (w.area.y, w.area.h) = (top, low - top);
            }
        }
        let runs: Vec<Run> = p
            .words
            .iter()
            .map(|w| Run {
                text: w.text.clone(),
                area: w.area,
                rtl: false,
                turn: 0,
                space: true,
            })
            .collect();
        let mut d = paper();
        let mut l = Layer::default();
        let id = d.page_ids()[0];
        l.add(&mut d, id, &runs).unwrap();
        l.finish(&mut d).unwrap();
        for (what, p) in [("file", arranged(&mut d)), ("recognised", vec![layout::recognised(&p)])] {
            assert_eq!(words(&p), straight(s), "{what} at {angle}");
            if s.len() == one.len() {
                one_table(&p, &format!("{what} at {angle}"));
            }
            for (w, seen) in s.iter().zip(p[0].segs.iter().flat_map(|s| &s.words)) {
                let (x, y) = w.at(w.wide() / 2.0, 0.0, 0.0);
                let a = &seen.1;
                let near = (a.x + a.w / 2.0 - x).abs() < 3.0 && a.y < y - 3.0 && a.bottom() > y - 1.5;
                assert!(near && a.h < w.size * 1.35, "{what} at {angle}: {seen:?}");
            }
        }
    }
}

#[test]
fn words_pressed_together_with_their_spaces_stay_in_their_lines() {
    // Some programs write a word and the space after it as wide as the word, and some lines of a tilted page level,
    // or only their letters at the angle.
    let s = sheet();
    for (angle, few) in [
        (0.0, true),
        (0.3, true),
        (0.6, true),
        (0.3, false),
        (0.6, false),
        (-0.6, true),
    ] {
        let mut ops = "3 Tr\n".to_owned();
        for w in &s {
            let level = (w.line % 4 == 1) == few;
            let lean: f32 = if level { 0.0 } else { angle };
            let level = level || w.line % 4 == 2;
            let (sin, cos) = lean.to_radians().sin_cos();
            let (x, y) = w.at(0.0, 0.0, angle);
            // A level line has the height of its middle.
            let mid = Print { x: 290.0, ..w.clone() }.at(0.0, 0.0, angle).1;
            let n = w.text.chars().count() as f32;
            ops += &format!(
                "BT /F0 {} Tf {} Tz {cos} {} {sin} {cos} {x} {} Tm ({} ) Tj ET\n",
                w.size,
                83.333 * n / (n + 1.0),
                -sin,
                842.0 - if level { mid } else { y },
                w.text
            );
        }
        let mut c = Canvas {
            ops,
            ..Default::default()
        };
        let font = [
            ("Type", name("Font")),
            ("Subtype", name("Type1")),
            ("BaseFont", name("Courier")),
        ];
        add_named(
            &mut c.fonts,
            "F",
            lopdf::Object::Dictionary(lopdf::Dictionary::from_iter(font)),
        );
        let mut d = paper();
        let id = d.page_ids()[0];
        c.place(&mut d, id, false).unwrap();
        let p = arranged(&mut d);
        assert_eq!(words(&p), straight(&s), "{angle} {few}");
        one_table(&p, &format!("{angle} {few}"));
    }
}

#[test]
fn text_that_is_meant_to_stand_at_an_angle_stays_as_it_is() {
    let s = sheet();
    let one = |text: &str, x: f32, y: f32, size: f32| Print {
        text: text.into(),
        x,
        y,
        size,
        line: 0,
    };
    // A straight page with a mark across it, a label on its side and a stamp that is a little askew.
    let mut d = paper();
    written(&mut d, &s, 0.0, 0);
    written(&mut d, &[one("CONFIDENTIAL", 200.0, 600.0, 40.0)], -45.0, 0);
    written(&mut d, &[one("Archive", 250.0, 700.0, 10.0)], 90.0, 0);
    written(&mut d, &[one("Received", 380.0, 700.0, 12.0)], 2.0, 0);
    let b = d.save().unwrap();
    let mut book = ff_convert::scene::Book::open(&b).unwrap();
    let mut scene = || book.scene(0, ff_convert::scene::Want::TEXT).unwrap();
    let (now, seen) = (layout::arrange(scene()), layout::arrange_as_seen(scene()));
    assert_eq!(format!("{now:?}"), format!("{seen:?}"));
    let turns: Vec<i32> = now.segs.iter().map(|s| s.turn).filter(|t| *t != 0).collect();
    assert_eq!(turns, [315, 90]);

    // The label keeps its angle on a tilted scan, and a typed line on it stays whole.
    let mut d = layered(&s, 2.0);
    written(&mut d, &[one("Archive", 250.0, 700.0, 10.0)], 90.0, 0);
    let typed = "Page 1 of 12 of the papers that were sent to the office in the spring of last year";
    written(&mut d, &[one(typed, 60.0, 800.0, 10.0)], 0.0, 0);
    let p = arranged(&mut d);
    let blocks: Vec<String> = p[0].blocks.iter().map(layout::Block::text).collect();
    assert!(
        blocks.iter().any(|b| b == typed) && blocks.iter().any(|b| b == "Archive"),
        "{blocks:?}"
    );
    one_table(&p, "with a label");
}

#[test]
fn a_table_found_on_a_tilted_page_can_be_marked_again() {
    let p = arranged(&mut layered(&sheet(), -3.0));
    let found = tables::collect(&p, &TableOptions::default());
    // The area is that of the page as it is seen: 180 above its middle the sheet has moved to the left.
    let area = found[0].parts[0].area;
    assert!((area.x - 60.0 + 6.0).abs() < 4.0, "{area:?}");
    let again = TableOptions {
        areas: found[0].parts.clone(),
        ..Default::default()
    };
    let marked = tables::collect(&p, &again);
    assert_eq!(tables::rows(&marked[0]), tables::rows(&found[0]));
    let near = |a: &Area, b: &Area| (a.x - b.x).abs() < 0.1 && (a.y - b.y).abs() < 0.1;
    assert!(near(&marked[0].parts[0].area, &area));
}

/// Numbers that look like chance and are the same every time.
struct Dice(u64);
impl Dice {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % below
    }
}
/// Level pages with little text: labels all over, words in boxes, or lines around the middle.
fn sparse(kind: &str, seed: u64) -> Vec<Print> {
    let mut d = Dice(seed * 7919 + 17);
    for _ in 0..5 {
        d.next(2);
    }
    let mut out: Vec<Print> = vec![];
    let mut line = 0;
    let mut put = |d: &mut Dice, n: usize, x: f32, y: f32, size: f32| {
        let mut x = x;
        for _ in 0..n {
            let p = Print {
                text: WORDS[d.next(23)].into(),
                x,
                y,
                size,
                line,
            };
            x += p.wide() + size * 0.35;
            out.push(p);
        }
        line += 1;
        x
    };
    match kind {
        "labels" => {
            for _ in 0..12 + d.next(30) {
                let (x, y) = (40 + d.next(440), 60 + d.next(700));
                let n = 1 + d.next(2);
                put(&mut d, n, x as f32, y as f32, 10.0);
            }
        }
        "boxes" => {
            let (across, down) = (2 + d.next(3), 3 + d.next(5));
            for r in 0..down {
                for c in 0..across {
                    let (x, y) = (50 + c * 500 / across + d.next(14), 90 + r * 640 / down + d.next(14));
                    for k in 0..1 + d.next(2) {
                        let n = 1 + d.next(2);
                        put(&mut d, n, x as f32, (y + k * 12) as f32, 10.0);
                    }
                }
            }
        }
        _ => {
            let mut y = 90.0;
            for _ in 0..6 + d.next(12) {
                let size = [10.0, 12.0, 16.0][d.next(3)];
                let n = 1 + d.next(5);
                put(&mut d, n, 0.0, y, size);
                y += size * 1.3 + d.next(20) as f32;
            }
        }
    }
    if kind == "centred" {
        for l in 0..=out.last().map_or(0, |p| p.line) {
            let end = out
                .iter()
                .filter(|p| p.line == l)
                .map(|p| p.x + p.wide())
                .fold(0.0, f32::max);
            out.iter_mut()
                .filter(|p| p.line == l)
                .for_each(|p| p.x += 297.5 - end / 2.0);
        }
    }
    out
}

#[test]
fn level_pages_with_little_text_are_not_turned() {
    use ff_convert::scene::{Book, Want};
    let mut turned = vec![];
    for kind in ["labels", "boxes", "centred"] {
        for seed in 0..60 {
            let s = sparse(kind, seed);
            let mut visible = paper();
            written(&mut visible, &s, 0.0, 0);
            let mut hidden = paper();
            written(&mut hidden, &s, 0.0, 3);
            for (what, mut d) in [("seen", visible), ("hidden", hidden), ("own", layered(&s, 0.0))] {
                let b = d.save().unwrap();
                let mut scene = Book::open(&b).unwrap().scene(0, Want::TEXT).unwrap();
                // A picture covers the page.
                scene.read = true;
                if !format!("{:?}", layout::arrange(scene).tilt).contains("angle: 0.0,") {
                    turned.push((kind, what));
                }
            }
            // Only the places of the words tell it here.
            let ink = read(&s, 0.0);
            let p = layout::recognised(&ink);
            let mut at: Vec<f32> = p
                .segs
                .iter()
                .flat_map(|s| &s.words)
                .map(|w| w.1.x + w.1.w / 2.0)
                .collect();
            let mut was: Vec<f32> = ink.words.iter().map(|w| w.area.x + w.area.w / 2.0).collect();
            at.sort_by(f32::total_cmp);
            was.sort_by(f32::total_cmp);
            if at.len() != was.len() || at.iter().zip(&was).any(|(a, b)| (a - b).abs() > 0.3) {
                turned.push((kind, "recognised"));
            }
        }
    }
    let mut count = std::collections::BTreeMap::new();
    turned.iter().for_each(|t| *count.entry(t).or_insert(0) += 1);
    assert!(!turned.iter().any(|t| t.1 == "seen"), "of 60 each: {count:?}");
    // Recognised words tell no angle of their own, so that a few boxes can still stand in lines by chance.
    assert!(count.values().all(|n| *n < 3), "of 60 each: {count:?}");
}

#[test]
fn a_letter_read_as_a_line_stays_and_a_line_between_columns_goes() {
    let mut s = vec![];
    let mut put = |text: &str, x: f32, y: f32, line: u32| {
        let p = Print {
            text: text.into(),
            x,
            y,
            size: 10.0,
            line,
        };
        let end = x + p.wide();
        s.push(p);
        end
    };
    for l in 0..8u32 {
        let y = 100.0 + 13.0 * l as f32;
        let mut x = put("|", 60.0, y, l) + 3.0;
        for n in 0..9 {
            x = put(&format!("{}{l}", WORDS[(l as usize * 5 + n) % 23]), x, y, l) + 3.0;
        }
    }
    for l in 8..13u32 {
        let y = 160.0 + 13.0 * l as f32;
        put(&format!("left{l}"), 60.0, y, l);
        put("|", 160.0, y, l);
        put(&format!("right{l}"), 180.0, y, l);
    }
    let want: Vec<String> = s
        .iter()
        .filter(|p| p.text != "|" || p.line < 8)
        .map(|p| p.text.clone())
        .collect();
    let sorted = |mut v: Vec<String>| {
        v.sort();
        v
    };
    for angle in [0.0, 1.0] {
        for p in [
            arranged(&mut layered(&s, angle)),
            vec![layout::recognised(&read(&s, angle))],
        ] {
            assert_eq!(sorted(words(&p)), sorted(want.clone()), "{angle}");
        }
    }
}

#[test]
fn many_upright_lines_take_no_time() {
    let word = |text: &str, x: f32, y: f32, line: u32| OcrWord {
        text: text.into(),
        area: Area { x, y, w: 1.0, h: 2.0 },
        confidence: 90.0,
        line,
        block: 0,
        space: true,
        turn: None,
    };
    let mut p = read(&[], 0.0);
    for l in 0..400u32 {
        p.words
            .extend((0..280).map(|n| word("|", 5.0 + 2.05 * n as f32, 2.05 * l as f32, l)));
    }
    let start = std::time::Instant::now();
    layout::recognised(&p);
    assert!(start.elapsed().as_secs() < 15, "{:?}", start.elapsed());
}

/// Pages with few words in a line: rows of a list, a form in two columns, a short letter.
fn short(kind: &str) -> Vec<Print> {
    let mut out = vec![];
    let mut put = |text: &str, x: f32, y: f32, line: usize| {
        let p = Print {
            text: text.into(),
            x,
            y,
            size: 10.0,
            line: line as u32,
        };
        let end = x + p.wide();
        out.push(p);
        end
    };
    match kind {
        "list" => {
            for r in 0..20 {
                let y = 120.0 + 18.0 * r as f32;
                let (a, b, c) = (
                    format!("Item{r}"),
                    format!("{}", r * 7 % 90 + 1),
                    format!("{}.5", r + 2),
                );
                put(if r == 0 { "Article" } else { &a }, 60.0, y, r);
                put(if r == 0 { "Pieces" } else { &b }, 260.0, y, r);
                put(if r == 0 { "Price" } else { &c }, 460.0, y, r);
            }
        }
        "few" => {
            for r in 0..6 {
                let y = 150.0 + 21.0 * r as f32;
                put(&format!("Part{r}"), 70.0, y, r);
                put(&format!("{}", r * 9 + 4), 240.0, y, r);
                put(&format!("{}", r * 5 + 11), 480.0, y, r);
            }
        }
        "form" => {
            for r in 0..14 {
                let y = 120.0 + 20.0 * r as f32;
                put(&format!("Label{r}"), 60.0, y, r);
                put(&format!("value{r}"), 400.0, y, r);
            }
        }
        _ => {
            for r in 0..4 {
                let mut x = 60.0;
                for n in 0..13 {
                    x = put(
                        &format!("{}{r}", WORDS[(r * 5 + n) % 23]),
                        x,
                        120.0 + 13.0 * r as f32,
                        r,
                    ) + 3.5;
                }
            }
        }
    }
    out
}

#[test]
fn tilted_pages_with_short_lines_are_read_line_by_line() {
    for kind in ["list", "few", "form", "letter"] {
        let s = short(kind);
        for angle in [0.0, 0.6, 1.0, 1.5, 2.0, 3.0, -1.5, -2.0, -3.0] {
            // Other programs write level words where they stand on the page.
            let level: Vec<Print> = s
                .iter()
                .map(|w| {
                    let (x, y) = w.at(0.0, 0.0, angle);
                    Print { x, y, ..w.clone() }
                })
                .collect();
            let mut d = paper();
            written(&mut d, &level, 0.0, 3);
            let mut scene = ff_convert::scene::Book::open(&d.save().unwrap())
                .unwrap()
                .scene(0, ff_convert::scene::Want::TEXT)
                .unwrap();
            scene.read = true;
            for (what, p) in [
                ("own", arranged(&mut layered(&s, angle))),
                ("recognised", vec![layout::recognised(&read(&s, angle))]),
                ("other", vec![layout::arrange(scene)]),
            ] {
                let said = text::plain(&p);
                let lines: Vec<Vec<&str>> = said
                    .lines()
                    .map(|l| l.split_whitespace().collect::<Vec<_>>())
                    .filter(|l| !l.is_empty())
                    .collect();
                if kind == "letter" {
                    assert_eq!(lines.concat(), straight(&s), "{what} {angle}");
                } else {
                    let want: Vec<Vec<&str>> = s
                        .chunk_by(|a, b| a.line == b.line)
                        .map(|l| l.iter().map(|w| w.text.as_str()).collect())
                        .collect();
                    assert_eq!(lines, want, "{kind} {what} {angle}");
                }
            }
        }
    }
}

#[test]
fn hidden_words_from_the_right_keep_their_letters_in_order_on_turned_pages() {
    let said = ["שלום", "חברים", "ירושלים", "مدرسة", "كتاب", "مرحبا"];
    for turned in [0, 90, 180, 270] {
        for turn in [0, 90, 180, 270] {
            let mut d = paper();
            let id = d.page_ids()[0];
            d.d.get_dictionary_mut(id).unwrap().set("Rotate", turned as i64);
            let runs: Vec<Run> = said
                .iter()
                .enumerate()
                .map(|(n, w)| {
                    let (x, y) = (100.0 + 60.0 * n as f32, 150.0 + 50.0 * n as f32);
                    let (long, high) = (w.chars().count() as f32 * 6.0, 12.0);
                    let (w_, h) = if turn % 180 == 0 { (long, high) } else { (high, long) };
                    Run {
                        text: w.to_string(),
                        area: Area { x, y, w: w_, h },
                        rtl: true,
                        turn,
                        space: true,
                    }
                })
                .collect();
            let mut l = Layer::default();
            assert!(l.add(&mut d, id, &runs).unwrap().iter().all(|ok| *ok));
            l.finish(&mut d).unwrap();
            let p = arranged(&mut d);
            let mut got: Vec<String> = p[0].segs.iter().map(|s| s.text.trim().to_owned()).collect();
            let mut want = said.map(str::to_owned);
            got.sort();
            want.sort();
            assert_eq!(got, want, "page {turned}, words {turn}");
            assert!(
                p[0].segs.iter().all(|s| s.turn == turn as i32),
                "page {turned}, words {turn}"
            );
        }
    }
}

#[test]
fn lines_between_columns_go_however_close_they_are_to_a_word() {
    for gap in [1.0, 2.5, 4.0, 6.0, 8.0] {
        let mut s = vec![];
        for r in 0..7u32 {
            let y = 120.0 + 18.0 * r as f32;
            // The edge, a line after a short word, and one that a long word touches in one row.
            let name = if r == 3 {
                "Adjustablewrenches".into()
            } else {
                format!("tool{r}")
            };
            let long = 5.0 * name.len() as f32;
            let right = if r == 3 { 60.0 + long + 1.0 } else { 151.0 };
            for (text, x) in [
                ("|".to_owned(), 60.0 - gap - 5.0),
                (name, 60.0),
                ("|".to_owned(), right),
                (format!("{}", r + 3), 156.0 + gap),
                ("|".to_owned(), 250.0),
                (format!("{}.5", r + 1), 255.0 + gap),
            ] {
                s.push(Print {
                    text,
                    x,
                    y,
                    size: 10.0,
                    line: r,
                });
            }
        }
        for p in [
            arranged(&mut layered(&s, 0.0)),
            vec![layout::recognised(&read(&s, 0.0))],
        ] {
            let said = text::plain(&p);
            assert!(!said.contains('|'), "{gap}: {said}");
        }
    }
}

#[test]
fn a_page_of_any_width_is_read() {
    for wide in [4e6, 4e8, 1e12] {
        let mut p = read(&[], 0.0);
        p.width = wide;
        for l in 0..5u32 {
            for n in 0..6 {
                p.words.push(OcrWord {
                    text: if n % 2 == 1 { "|".into() } else { format!("word{l}{n}") },
                    area: Area {
                        x: wide * 0.15 * (n + 1) as f32,
                        y: 100.0 + 20.0 * l as f32,
                        w: 20.0,
                        h: 7.0,
                    },
                    confidence: 90.0,
                    line: l,
                    block: 0,
                    space: true,
                    turn: None,
                });
            }
        }
        let said = text::plain(&[layout::recognised(&p)]);
        assert!(said.contains("word44"), "{wide}: {said}");
    }
}
