//! A sheet lies in a scanner at a slight angle, and the words read from it follow that angle. Here they are
//! brought back to level lines, so that everything after can take words of one height for one line.
use crate::scene::{centre, Seg};
use ff_core::{Area, TableArea};
use ff_pdf::{layer, render::union};
use std::collections::{HashMap, HashSet};

/// Degrees. Text at a larger angle is meant to stand so, and at a smaller one it needs no help.
const MOST: f32 = 5.0;
const LEAST: f32 = 0.15;
/// How far the box of a letter reaches above and below its baseline, in parts of the size.
const ABOVE: f32 = 0.93;
const BELOW: f32 = 0.22;
/// Room that a font leaves on each side of the ink.
const BESIDE: f32 = 0.07;

/// By how much a page was turned to make its lines level, clockwise in radians, and around which point.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Tilt {
    angle: f32,
    x: f32,
    y: f32,
}
impl Tilt {
    fn turned(&self, x: f32, y: f32, angle: f32) -> (f32, f32) {
        let (sin, cos) = angle.sin_cos();
        let (dx, dy) = (x - self.x, y - self.y);
        (self.x + dx * cos - dy * sin, self.y + dx * sin + dy * cos)
    }
    fn moved(&self, t: &TableArea, angle: f32) -> TableArea {
        let (x, y) = centre(&t.area);
        let to = self.turned(x, y, angle);
        let (dx, dy) = (to.0 - x, to.1 - y);
        TableArea {
            area: Area {
                x: t.area.x + dx,
                y: t.area.y + dy,
                ..t.area
            },
            columns: t.columns.iter().map(|x| x + dx).collect(),
            rows: t.rows.iter().map(|y| y + dy).collect(),
            ..t.clone()
        }
    }
    /// A table marked on the page as it is seen, where its words are after straightening.
    pub fn level(&self, t: &TableArea) -> TableArea {
        self.moved(t, -self.angle)
    }
    /// The other way round.
    pub fn seen(&self, t: &TableArea) -> TableArea {
        self.moved(t, self.angle)
    }
}

/// Words that share one box, which are a line, or a single piece of text.
struct Unit {
    /// First piece and the one after the last.
    from: usize,
    to: usize,
    area: Area,
    /// Height at which the first word begins: the top of its letters, or their foot where the text rises.
    start: f32,
    text: String,
    /// The box fits the ink closely, as recognition gives it, rather than the measures of a font.
    ink: bool,
    /// Words that share the box.
    words: usize,
}
impl Unit {
    fn line(&self) -> bool {
        self.words > 1
    }
    fn letters(&self) -> usize {
        self.text.chars().filter(|c| c.is_alphanumeric()).count()
    }
    /// The height without what the angle adds to it.
    fn height(&self, tan: f32) -> f32 {
        if self.ink {
            (self.area.h - self.area.w * tan.abs()).max(self.area.h * 0.4)
        } else {
            self.area.h
        }
    }
    /// Baseline at the middle of the piece, and the size of its letters, where they tell.
    fn base(&self, tan: f32) -> Option<(f32, f32)> {
        let (up, low) = reach(&self.text).filter(|_| self.ink)?;
        let size = self.height(tan) / (up + low);
        Some((centre(&self.area).1 + self.height(tan) / 2.0 - low * size, size))
    }
}
/// How far the ink of a word reaches above and below its baseline, in parts of the size. Only known for Latin
/// letters and digits.
fn reach(text: &str) -> Option<(f32, f32)> {
    let mut r: Option<(f32, f32)> = None;
    for c in text.chars().filter(|c| c.is_alphanumeric()) {
        let one = match c {
            'g' | 'p' | 'q' | 'y' | 'ç' => (0.52, 0.21),
            'j' | 'Q' => (0.72, 0.21),
            'a' | 'c' | 'e' | 'm' | 'n' | 'o' | 'r' | 's' | 'u' | 'v' | 'w' | 'x' | 'z' | 'ı' | 'æ' | 'œ' | 'ø' => {
                (0.52, 0.0)
            }
            'À'..='Þ' => (0.88, 0.0),
            c if c.is_ascii() || matches!(c, 'ß'..='ž') => (0.72, 0.0),
            _ => return None,
        };
        r = Some(r.map_or(one, |r| (r.0.max(one.0), r.1.max(one.1))));
    }
    let r = r?;
    let marks = |m: &[char]| text.contains(m);
    Some((
        if marks(&['(', ')', '[', ']', '/', '|', '%', '€', '$', '"', '\'']) {
            r.0.max(0.73)
        } else {
            r.0
        },
        if marks(&['(', ')', '[', ']', '|']) {
            0.21
        } else if marks(&[',', ';']) {
            r.1.max(0.12)
        } else {
            r.1
        },
    ))
}
fn middle(mut v: Vec<(f32, usize)>) -> f32 {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = v.iter().map(|x| x.1).sum::<usize>() / 2;
    let mut n = 0;
    let at = v.iter().find(|x| {
        n += x.1;
        n > half
    });
    at.or(v.last()).map_or(0.0, |x| x.0)
}

/// The angle at which most text was written, if that is a slight one.
fn written(segs: &[Seg]) -> f32 {
    let slight: Vec<(f32, usize)> = segs
        .iter()
        .filter(|s| s.lean.abs() <= MOST)
        .map(|s| (s.lean, s.text.len()))
        .collect();
    let all: usize = segs.iter().map(|s| s.text.len()).sum();
    if slight.iter().map(|s| s.1).sum::<usize>() * 2 > all {
        middle(slight)
    } else {
        0.0
    }
}
/// Finds the angle with the highest score, where that is clearly more than the score of a level page.
fn best(most: f32, clear: f32, mut score: impl FnMut(f32) -> f32) -> f32 {
    let level = score(0.0);
    let mut best = (level, 0.0f32);
    for (by, n) in [(0.1, (most / 0.1).ceil() as i32), (0.02, 5)] {
        let mid = best.1;
        for k in -n..=n {
            let angle = mid + k as f32 * by;
            let s = score(angle);
            // Of two that are as good, the smaller angle is likelier.
            if s > best.0 * 1.01 || s > best.0 && angle.abs() < best.1.abs() {
                best = (s, angle);
            }
        }
    }
    // Lines that would be better still at a larger angle do not stand at this one.
    if best.0 > level * clear && best.1.abs() < most - 0.05 {
        best.1
    } else {
        0.0
    }
}
/// Adds up what falls on the same place. What lies between two steps counts for both, so that it does not matter
/// where the steps are.
#[derive(Default)]
struct Profile(HashMap<i32, f32>);
impl Profile {
    fn add(&mut self, at: f32, weight: f32) {
        let (low, part) = (at.floor(), at - at.floor());
        *self.0.entry(low as i32).or_default() += weight * (1.0 - part);
        *self.0.entry((low as i32).saturating_add(1)).or_default() += weight * part;
    }
    fn take(&mut self) -> f32 {
        self.0.drain().map(|v| v.1 * v.1).sum()
    }
}
/// The angle of recognised words. Programs often write every one of them level, and only their places follow the
/// page.
fn found(units: &[Unit], wide: f32) -> f32 {
    let units: Vec<&Unit> = units.iter().filter(|u| u.letters() > 0).collect();
    let count = |lines: bool| {
        let of = units.iter().filter(|u| u.line() == lines);
        of.map(|u| u.letters()).sum::<usize>()
    };
    let angle = if count(true) > count(false) {
        by_edges(&units)
    } else {
        by_words(&units, wide)
    };
    if angle != 0.0 && stands(&units, angle) {
        angle
    } else {
        0.0
    }
}
/// Whether the lines of a page stand at an angle. Labels spread over a page seem to line up at some angle too, but
/// words that follow each other closely tell how their line slopes. Where there are too few of those, the angle has
/// to put most words into lines, and into more of them than chance would.
fn stands(units: &[&Unit], angle: f32) -> bool {
    let (sin, cos) = angle.to_radians().sin_cos();
    let tan = sin / cos;
    let high = middle(units.iter().map(|u| (u.height(tan), 1)).collect());
    let place = |u: &Unit| {
        let (x, y) = centre(&u.area);
        (x, u.base(tan).map_or(y, |b| b.0))
    };
    let (mut pairs, mut rise, mut run) = (0, 0.0, 0.0);
    for w in units.windows(2) {
        let gap = w[1].area.x - w[0].area.right();
        let back = w[0].area.x - w[1].area.right();
        let ((ax, ay), (bx, by)) = (place(w[0]), place(w[1]));
        let beside = |gap: f32| gap > -0.3 * high && gap < high;
        if (beside(gap) || beside(back)) && (by - ay).abs() < high * 0.5 {
            pairs += 1;
            rise += (by - ay) * (bx - ax);
            run += (bx - ax) * (bx - ax);
        }
    }
    let slope = if run > 0.0 { rise / run / tan } else { 0.0 };
    if pairs > 2 && slope < 0.5 {
        return false;
    }
    if pairs > 11 && slope < 1.5 {
        return true;
    }
    let mut at: Vec<(f32, usize)> = units
        .iter()
        .map(|u| {
            let (x, y) = place(u);
            (y * cos - x * sin, u.words)
        })
        .collect();
    at.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Lines as height, words and boxes.
    let lines = |room: f32| {
        let mut lines: Vec<(f32, usize, usize)> = vec![];
        for (y, words) in &at {
            match lines.last_mut().filter(|l| y - l.0 < high * room) {
                Some(l) => (l.1, l.2) = (l.1 + words, l.2 + 1),
                None => lines.push((*y, *words, 1)),
            }
        }
        lines
    };
    let all: usize = at.iter().map(|l| l.1).sum();
    let most = |room: f32, least: usize, part: usize, good: &dyn Fn(&(f32, usize, usize)) -> bool| {
        let v: Vec<usize> = lines(room).iter().filter(|l| good(l)).map(|l| l.1).collect();
        v.len() >= least && v.iter().sum::<usize>() * 10 >= all * part
    };
    // The fewer the lines, the closer and the more of the words they have to hold.
    most(0.35, 5, 6, &|l| l.1 > 3) || most(0.35, 8, 6, &|l| l.2 > 1) || most(0.2, 5, 9, &|l| l.2 > 1)
}
/// The angle at which words stand in the fewest lines.
fn by_words(units: &[&Unit], wide: f32) -> f32 {
    // Lines across the page have their middles under each other at any angle.
    let (long, units): (Vec<&Unit>, Vec<&Unit>) = units.iter().partition(|u| u.area.w > wide * 0.4);
    if units.len() < 6 {
        return 0.0;
    }
    let same: f32 = long.iter().map(|u| u.area.w * u.area.w).sum();
    let high = middle(units.iter().map(|u| (u.area.h, 1)).collect());
    let known = units.iter().filter(|u| u.base(0.0).is_some()).count() * 2 > units.len();
    let step = (high * if known { 0.1 } else { 0.16 }).max(0.2);
    let mut lines = Profile::default();
    let mut score = |angle: f32| {
        let (sin, cos) = angle.to_radians().sin_cos();
        for u in &units {
            let (x, y) = centre(&u.area);
            let y = u.base(sin / cos).map_or(y, |b| b.0);
            lines.add((y * cos - x * sin) / step, u.area.w);
        }
        same + lines.take()
    };
    let angle = best(MOST, 1.15, &mut score);
    if angle == 0.0 {
        return 0.0;
    }
    // Where all rows are as far apart, the words of one row can also stand in line with those of the next. Then the
    // columns tell which angle it is.
    let (mut left, mut right) = (Profile::default(), Profile::default());
    let mut edges = |angle: f32| {
        let (sin, cos) = angle.to_radians().sin_cos();
        for u in &units {
            let y = centre(&u.area).1 * sin;
            left.add(u.area.x * cos + y, 1.0);
            right.add(u.area.right() * cos + y, 1.0);
        }
        left.take().max(right.take())
    };
    let enough = score(angle) * 0.9;
    let mut pick = (edges(angle), angle);
    let n = (MOST / 0.1) as i32;
    let coarse: Vec<f32> = (-n..=n).map(|k| score(k as f32 * 0.1)).collect();
    for (k, s) in (-n..=n).zip(&coarse) {
        let mid = k as f32 * 0.1;
        let i = (k + n) as usize;
        let peak = i > 0 && coarse[i - 1] <= *s && coarse.get(i + 1).is_some_and(|x| x < s);
        if !peak || *s < enough * 0.7 || (mid - angle).abs() < 0.5 || mid.abs() < LEAST {
            continue;
        }
        let fine = (-5..=5).map(|k| mid + k as f32 * 0.02).map(|a| (score(a), a));
        let top = fine.fold((0.0, mid), |a: (f32, f32), b| if b.0 > a.0 { b } else { a });
        if top.0 >= enough {
            let e = edges(top.1);
            if e > pick.0 * 1.2 {
                pick = (e, top.1);
            }
        }
    }
    pick.1
}
/// The angle at which the most lines begin, end or have their middles under each other. A line whose words share
/// one box does not say how it slopes, but its box is higher the more it does, which limits the angle.
fn by_edges(units: &[&Unit]) -> f32 {
    let lines: Vec<&&Unit> = units.iter().filter(|u| u.line()).collect();
    if lines.len() < 6 {
        return 0.0;
    }
    let most = middle(
        lines
            .iter()
            .map(|u| ((u.area.h * 0.7 / u.area.w.max(1.0)).atan().to_degrees(), u.letters()))
            .collect(),
    );
    let (mut left, mut mid, mut right) = (Profile::default(), Profile::default(), Profile::default());
    best(most.min(MOST) + 0.1, 1.3, |angle| {
        let (sin, cos) = angle.to_radians().sin_cos();
        for u in &lines {
            let (x, y) = centre(&u.area);
            let y = y * sin;
            left.add(u.area.x * cos + y, 1.0);
            mid.add(x * cos + y, 1.0);
            right.add(u.area.right() * cos + y, 1.0);
        }
        left.take().max(mid.take()).max(right.take())
    })
}

/// Makes the lines of a page level when most of its text stands at a slight angle, and gives the words of a
/// recognised line one height. `read` says that the words were read from a picture. Text at other angles and text
/// typed onto a scan stay where they are. `ink` gives the box of the ink of a recognised word, where that is known.
/// A line between columns that was read as a letter loses its text.
pub fn straighten(segs: &mut [Seg], wide: f32, read: bool, ink: &dyn Fn(&Seg) -> Option<Area>) -> Tilt {
    let own = written(segs);
    let count = |s: &Seg| s.words.len().max(1);
    let moves = |s: &Seg| {
        if own.abs() >= 0.1 {
            (s.lean - own).abs() < 1.0 || s.hidden && s.lean.abs() < 0.1
        } else {
            // Some programs write a few lines at the angle and the others level.
            let lean = if s.hidden && read { MOST } else { 0.1 };
            s.lean.abs() < lean && (ink(s).is_some() || read && s.hidden)
        }
    };
    // At some angle the first word of a line stands exactly as high as the last one of the line before.
    let back = |line: &Area, s: &Seg, area: &Area| {
        area.right() < line.x - 3.0 * area.h && !s.text.chars().any(ff_pdf::bidi::is_rtl)
    };
    let mut units: Vec<Unit> = vec![];
    for (i, s) in segs.iter().enumerate().filter(|(_, s)| moves(s)) {
        let (ink, area) = (ink(s).is_some(), ink(s).unwrap_or(s.area));
        let start = if s.lean <= -0.1 { area.bottom() } else { area.y };
        match units.last_mut() {
            Some(u)
                if u.to == i
                    && !back(&u.area, s, &area)
                    && u.ink == ink
                    && (s.lean - segs[u.from].lean).abs() < 0.05
                    && (u.start - start).abs() < if ink { 0.02 } else { 0.1 }
                    && (!ink || (u.area.h - area.h).abs() < 0.02) =>
            {
                u.to = i + 1;
                u.area = union(&u.area, &area);
                u.text += &s.text;
                u.words += count(s);
            }
            _ => units.push(Unit {
                from: i,
                to: i + 1,
                area,
                start,
                text: s.text.clone(),
                ink,
                words: count(s),
            }),
        }
    }
    let Some(first) = units.first() else {
        return Tilt::default();
    };
    let angle = if own.abs() >= 0.1 { own } else { found(&units, wide) };
    let mut tilt = Tilt::default();
    if angle.abs() >= LEAST {
        let (x, y) = centre(&units.iter().fold(first.area, |a, u| union(&a, &u.area)));
        let angle = angle.to_radians();
        tilt = Tilt { angle, x, y };
        for u in &mut units {
            turn(&tilt, u, &mut segs[u.from..u.to]);
        }
    }
    settle(segs, &units);
    tilt
}
fn turn(t: &Tilt, u: &mut Unit, segs: &mut [Seg]) {
    let (sin, tan) = (t.angle.sin(), t.angle.tan());
    let (cx, mut cy) = centre(&u.area);
    // Letters written at the angle have boxes that hold them at that angle.
    let written = segs[0].lean.abs() >= 0.1;
    let high = if written {
        segs[0].size * (ABOVE + BELOW)
    } else {
        u.height(tan)
    };
    // Some programs write the letters at the angle and yet begin all words of a line at one height.
    let own = written && segs.len() == 1;
    if written {
        cy = u.start + high / 2.0 * segs[0].lean.signum();
    }
    let move_to = |a: &Area| {
        let (x, y) = centre(a);
        let (x, y) = t.turned(x, if own { y } else { cy + (x - cx) * tan }, -t.angle);
        let w = (a.w - high * sin.abs()).max(a.w * 0.5);
        Area {
            x: x - w / 2.0,
            y: y - high / 2.0,
            w,
            h: high,
        }
    };
    for s in segs.iter_mut() {
        s.words.iter_mut().for_each(|w| w.1 = move_to(&w.1));
        if !written {
            s.size *= high / u.area.h.max(0.01);
        }
        s.area = match s.words.split_first() {
            Some((f, rest)) => rest.iter().fold(f.1, |a, w| union(&a, &w.1)),
            None => move_to(&s.area),
        };
        (s.turn, s.lean) = (0, 0.0);
    }
    u.area = segs.iter().skip(1).fold(segs[0].area, |a, s| union(&a, &s.area));
}
/// Recognised words have boxes as high as their ink, so `one` is lower than `gap`. The words of a line get the box
/// that a font of their size would give them.
fn settle(segs: &mut [Seg], units: &[Unit]) {
    // Lines as first and last unit, with top and bottom.
    let mut lines: Vec<(usize, usize, f32, f32)> = vec![];
    for (n, u) in units.iter().enumerate() {
        let (top, low) = (u.area.y, u.area.bottom());
        if let Some(l) = lines.last_mut().filter(|l| u.ink && units[l.0].ink) {
            let common = low.min(l.3) - top.max(l.2);
            if common > 0.5 * u.area.h.min(l.3 - l.2) {
                l.1 = n + 1;
                // Signs such as a line between two columns say nothing about the height.
                if u.letters() > 0 {
                    (l.2, l.3) = (l.2.min(top), l.3.max(low));
                }
                continue;
            }
        }
        lines.push((n, n + 1, top, low));
    }
    lines.retain(|l| units[l.0].ink);
    let known: Vec<Option<(f32, f32)>> = lines
        .iter()
        .map(|l| {
            let of: Vec<(&Unit, usize)> = units[l.0..l.1].iter().map(|u| (u, u.letters())).collect();
            let bases: Vec<((f32, f32), usize)> = of.iter().filter_map(|u| Some((u.0.base(0.0)?, u.1))).collect();
            let all: usize = of.iter().map(|u| u.1).sum();
            (all > 0 && bases.iter().map(|b| b.1).sum::<usize>() * 2 > all).then(|| {
                let of = |f: fn(&(f32, f32)) -> f32| middle(bases.iter().map(|b| (f(&b.0), b.1)).collect());
                (of(|b| b.0), of(|b| b.1))
            })
        })
        .collect();
    let letters = |l: &(usize, usize, f32, f32)| units[l.0..l.1].iter().map(Unit::letters).sum::<usize>();
    let sizes = lines
        .iter()
        .zip(&known)
        .filter_map(|(l, k)| Some((k.as_ref()?.1, letters(l))));
    let body = middle(sizes.collect());
    let rules = rules(segs, units, &lines);
    for (l, k) in lines.iter().zip(known) {
        for i in units[l.0..l.1].iter().flat_map(|u| u.from..u.to) {
            let s = &mut segs[i];
            if rules.contains(&i) {
                s.text.clear();
                continue;
            }
            let (y, h, size) = match k {
                Some((base, size)) => {
                    let size = if (size - body).abs() < body * 0.12 { body } else { size };
                    let size = (size * 2.0).round() / 2.0;
                    (base - ABOVE * size, (ABOVE + BELOW) * size, size)
                }
                None => {
                    // Most scripts reach over nine tenths of their size somewhere in a line.
                    let size = (l.3 - l.2) / 0.9;
                    let high = (ABOVE + BELOW) * size;
                    ((l.2 + l.3 - high) / 2.0, high, size)
                }
            };
            s.size = size;
            for a in s.words.iter_mut().map(|w| &mut w.1).chain([&mut s.area]) {
                (a.y, a.h) = (y, h);
                (a.x, a.w) = (a.x - BESIDE * size, a.w + 2.0 * BESIDE * size);
            }
        }
    }
}
/// Lines between columns that were read as letters. They stand under each other in at least three lines. An `I`
/// that was read so starts its line or follows a word, and the next word is as close.
fn rules(segs: &[Seg], units: &[Unit], lines: &[(usize, usize, f32, f32)]) -> HashSet<usize> {
    let mut bars: Vec<Bar> = vec![];
    for (n, l) in lines.iter().enumerate() {
        let of = || units[l.0..l.1].iter().flat_map(|u| u.from..u.to);
        if !of().any(|i| bar(&segs[i])) {
            continue;
        }
        let mut words: Vec<(f32, f32)> = of()
            .filter(|i| !bar(&segs[*i]))
            .map(|i| (segs[i].area.x, segs[i].area.right()))
            .collect();
        words.sort_by(|a, b| a.0.total_cmp(&b.0));
        for i in of().filter(|i| bar(&segs[*i])) {
            let a = &segs[i].area;
            let x = centre(a).0;
            let k = words.partition_point(|w| w.0 < x);
            let close = |gap: f32| gap < (l.3 - l.2) * 0.6;
            let next = words.get(k).is_some_and(|w| close(w.0 - a.right()));
            let first = k == 0;
            let word = next && (first || close(a.x - words[k - 1].1));
            bars.push(Bar {
                x,
                line: n,
                seg: i,
                word,
                first,
            });
        }
    }
    bars.sort_by(|a, b| a.x.total_cmp(&b.x));
    let found = stacked(&bars);
    // At the start of a line that has such lines further on it is the edge of the table.
    let ruled: HashSet<usize> = bars.iter().filter(|b| found.contains(&b.seg)).map(|b| b.line).collect();
    let mut edge = false;
    for b in bars.iter_mut().filter(|b| b.word && b.first && ruled.contains(&b.line)) {
        (b.word, edge) = (false, true);
    }
    if edge {
        stacked(&bars)
    } else {
        found
    }
}
struct Bar {
    x: f32,
    line: usize,
    seg: usize,
    /// Stands where a word would stand.
    word: bool,
    /// No word before it in its line.
    first: bool,
}
/// The bars that have bars of three lines less than four points away, not counting those that may be words.
fn stacked(bars: &[Bar]) -> HashSet<usize> {
    let mut found = HashSet::new();
    let mut near: HashMap<usize, usize> = HashMap::new();
    let (mut from, mut to) = (0, 0);
    for b in bars {
        while to < bars.len() && bars[to].x < b.x + 4.0 {
            if !bars[to].word {
                *near.entry(bars[to].line).or_default() += 1;
            }
            to += 1;
        }
        // On a page of any width, where four points may be too little to count.
        while from < to && bars[from].x <= b.x - 4.0 {
            if let Some(n) = near.get_mut(&bars[from].line).filter(|_| !bars[from].word) {
                *n -= 1;
                if *n == 0 {
                    near.remove(&bars[from].line);
                }
            }
            from += 1;
        }
        if near.len() > 2 {
            found.insert(b.seg);
        }
    }
    found
}
fn bar(s: &Seg) -> bool {
    matches!(s.text.trim(), "|" | "¦" | "│" | "||")
}
/// The ink of a word that was written by [`layer`]. Its letters are as large as the box of the ink is high.
pub fn of_layer(s: &Seg) -> Option<Area> {
    (s.hidden && s.look.font.ends_with(layer::FONT)).then(|| Area {
        y: s.area.bottom() - (BELOW - layer::BELOW as f32 + 1.0) * s.size,
        h: s.size,
        ..s.area
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_far_away_can_be_added_up() {
        let mut p = Profile::default();
        for at in [1e30, -1e30, f32::MAX] {
            p.add(at, 0.0);
        }
        p.add(2.5, 1.0);
        assert_eq!(p.take(), 0.5);
    }
}
