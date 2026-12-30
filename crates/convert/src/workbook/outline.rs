//! Rows and columns that fold away together. A file gives each of them a level. A group is a run of the same level or a
//! deeper one, and the line beside it shows whether the group is folded.
use super::edit::Change;
use ff_core::{FfError, Result};
use serde::Serialize;

/// As many levels as Excel has.
pub(super) const DEEPEST: usize = 7;
/// Runs of equal levels that are read for the screen. A sheet with more shows no groups, and the file keeps them.
const RUNS: usize = 20_000;
/// Groups that are shown, because each change of the sheet tells them again.
const GROUPS: usize = 2000;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Group {
    pub first: usize,
    pub last: usize,
    pub level: usize,
    pub folded: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    first: usize,
    last: usize,
    level: usize,
}
/// The levels of the rows, or of the columns. Positions start at one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Levels {
    /// In their order, without those of level zero.
    runs: Vec<Run>,
    /// The lines beside a folded group, in their order.
    marks: Vec<usize>,
    /// The line that sums a group up stands before it.
    pub before: bool,
    /// Every run is read, however many there are. A change of the file writes levels again and may not lose any.
    pub whole: bool,
    full: bool,
}
impl Levels {
    /// Adds what the file says of the next rows or columns.
    pub fn read(&mut self, first: usize, last: usize, level: usize, mark: bool) {
        if !self.whole && self.runs.len() + self.marks.len() >= RUNS {
            self.full = true;
            return;
        }
        if mark {
            self.marks.push(first);
        }
        if level > 0 {
            self.put(Run {
                first,
                last,
                level: level.min(DEEPEST),
            });
        }
    }
    fn put(&mut self, next: Run) {
        match self.runs.last_mut() {
            Some(run) if run.last + 1 == next.first && run.level == next.level => run.last = next.last,
            _ => self.runs.push(next),
        }
    }
    pub fn at(&self, line: usize) -> usize {
        let i = self.runs.partition_point(|r| r.last < line);
        self.runs.get(i).filter(|r| r.first <= line).map_or(0, |r| r.level)
    }
    /// The line that stands for a group while it is folded.
    fn beside(&self, first: usize, last: usize) -> Option<usize> {
        if self.before {
            first.checked_sub(1).filter(|n| *n > 0)
        } else {
            Some(last + 1)
        }
    }
    fn marked(&self, first: usize, last: usize) -> bool {
        self.beside(first, last)
            .is_some_and(|n| self.marks.binary_search(&n).is_ok())
    }
    /// `hidden` has the lines that are not shown, in their order.
    pub fn groups(&self, hidden: &[usize]) -> Vec<Group> {
        let mut out: Vec<Group> = vec![];
        if self.full {
            return out;
        }
        for level in 1..=DEEPEST {
            let mut now: Option<(usize, usize)> = None;
            let mut found = vec![];
            for run in self.runs.iter().filter(|r| r.level >= level) {
                match &mut now {
                    Some((_, last)) if *last + 1 == run.first => *last = run.last,
                    _ => found.extend(now.replace((run.first, run.last))),
                }
            }
            found.extend(now);
            let outer = out.len();
            for (first, last) in found {
                // A line can be two levels deep at once. One button is enough for that.
                if out[..outer].iter().any(|g| g.first == first && g.last == last) {
                    continue;
                }
                let gone = hidden.partition_point(|n| *n <= last) - hidden.partition_point(|n| *n < first);
                let inside = out[..outer]
                    .iter()
                    .any(|g| g.folded && g.first <= first && last <= g.last);
                let folded = gone == last + 1 - first && (!inside || self.marked(first, last));
                out.push(Group {
                    first,
                    last,
                    level,
                    folded,
                });
                if out.len() > GROUPS {
                    return vec![];
                }
            }
        }
        out.sort_unstable_by_key(|g| (g.first, g.level));
        out
    }
    /// Whether there are more groups than can be shown.
    pub fn too_many(&self) -> bool {
        self.full || !self.runs.is_empty() && self.groups(&[]).is_empty()
    }
    /// Puts lines one level deeper, or one level back. Nothing happens to the others.
    pub fn shift(&mut self, first: usize, last: usize, back: bool) -> Result<()> {
        let most = self
            .runs
            .iter()
            .filter(|r| r.last >= first && r.first <= last)
            .map(|r| r.level)
            .max();
        if back && most.is_none() {
            return Err(FfError::invalid("Nothing is grouped here."));
        }
        if !back && most == Some(DEEPEST) {
            return Err(FfError::invalid("Groups can be up to seven levels deep."));
        }
        let mut lines = vec![];
        // The next line of the selection that has no level yet.
        let mut next = first;
        for r in std::mem::take(&mut self.runs) {
            if r.last < first || r.first > last {
                lines.push(r);
                continue;
            }
            let (a, b) = (r.first.max(first), r.last.min(last));
            if !back && next < a {
                lines.push(Run {
                    first: next,
                    last: a - 1,
                    level: 1,
                });
            }
            next = b + 1;
            lines.push(Run { last: a - 1, ..r });
            lines.push(Run {
                first: a,
                last: b,
                level: if back { r.level - 1 } else { r.level + 1 },
            });
            lines.push(Run { first: b + 1, ..r });
        }
        if !back && next <= last {
            lines.push(Run {
                first: next,
                last,
                level: 1,
            });
        }
        lines.retain(|r| r.level > 0 && r.first <= r.last);
        lines.sort_unstable_by_key(|r| r.first);
        for run in lines {
            self.put(run);
        }
        Ok(())
    }
    pub fn deepest(&self) -> usize {
        self.runs.iter().map(|r| r.level).max().unwrap_or(0)
    }
    pub fn marks_line(&self, line: usize) -> bool {
        self.marks.binary_search(&line).is_ok()
    }
    /// Follows a row or column that is added, taken away or moved, as the file does.
    pub fn follow(&mut self, change: Change) {
        let old = std::mem::take(&mut self.runs);
        let level = |line: usize| {
            old.iter()
                .find(|r| (r.first..=r.last).contains(&line))
                .map_or(0, |r| r.level)
        };
        let carried = match change.to {
            Some(_) => level(change.at),
            None if change.delete => 0,
            // A new line between two of a group belongs to it.
            None => level(change.at).min(change.at.checked_sub(1).map_or(0, level)),
        };
        // First as if the line was taken away, then as if it was put in.
        let mut rest = vec![];
        if change.delete || change.to.is_some() {
            for r in old {
                let first = r.first - usize::from(r.first > change.at);
                let last = r.last.saturating_sub(usize::from(r.last >= change.at));
                if last >= first {
                    rest.push(Run { first, last, ..r });
                }
            }
        } else {
            rest = old;
        }
        let new = if change.delete {
            None
        } else {
            Some(change.to.unwrap_or(change.at))
        };
        let mut lines = vec![];
        for r in rest {
            match new {
                Some(at) if at <= r.first => lines.push(Run {
                    first: r.first + 1,
                    last: r.last + 1,
                    ..r
                }),
                Some(at) if at <= r.last => {
                    lines.push(Run { last: at - 1, ..r });
                    lines.push(Run {
                        first: at + 1,
                        last: r.last + 1,
                        ..r
                    });
                }
                _ => lines.push(r),
            }
        }
        if let Some(at) = new.filter(|_| carried > 0) {
            let i = lines.partition_point(|r| r.first < at);
            let run = Run {
                first: at,
                last: at,
                level: carried,
            };
            lines.insert(i, run);
        }
        for run in lines {
            self.put(run);
        }
        self.marks.retain_mut(|n| match change.remap(*n) {
            Ok(Some(next)) => {
                *n = next;
                true
            }
            _ => false,
        });
        self.marks.sort_unstable();
    }
    /// Folds a group away or shows it again. What is folded inside of it stays folded.
    pub fn fold(&mut self, first: usize, last: usize, closed: bool, hidden: &mut Vec<usize>) {
        let groups = self.groups(hidden);
        // Two groups become one when the line between them goes. Then only these lines hide or show.
        let level = groups
            .iter()
            .find(|g| (g.first, g.last) == (first, last))
            .map(|g| g.level);
        let nested = |g: &&Group| level.is_some_and(|l| g.level > l) && first <= g.first && g.last <= last;
        hidden.retain(|n| !(first..=last).contains(n));
        let side = self.beside(first, last).filter(|_| level.is_some());
        self.marks.retain(|n| Some(*n) != side);
        if closed {
            // One that was folded already is known by its line from now on.
            let inner = groups.iter().filter(nested).filter(|g| g.folded);
            let marks: Vec<_> = inner.filter_map(|g| self.beside(g.first, g.last)).chain(side).collect();
            self.marks.extend(marks);
            self.marks.sort_unstable();
            self.marks.dedup();
            hidden.extend(first..=last);
        } else {
            for g in groups.iter().filter(nested) {
                if self.marked(g.first, g.last) {
                    hidden.extend(g.first..=g.last);
                }
            }
        }
        hidden.sort_unstable();
        hidden.dedup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn levels(list: &[usize]) -> Levels {
        let mut out = Levels::default();
        for (i, level) in list.iter().enumerate() {
            out.read(i + 1, i + 1, *level, false);
        }
        out
    }
    fn shown(l: &Levels, hidden: &[usize]) -> Vec<(usize, usize, usize, bool)> {
        let all = l.groups(hidden).into_iter();
        all.map(|g| (g.first, g.last, g.level, g.folded)).collect()
    }
    #[test]
    fn a_group_inside_another_stays_folded_when_the_outer_one_opens() {
        let mut l = levels(&[0, 1, 2, 2, 1, 0]);
        let mut hidden = vec![];
        assert_eq!(shown(&l, &hidden), [(2, 5, 1, false), (3, 4, 2, false)]);
        l.fold(3, 4, true, &mut hidden);
        assert_eq!(hidden, [3, 4]);
        l.fold(2, 5, true, &mut hidden);
        assert_eq!(hidden, [2, 3, 4, 5]);
        assert_eq!(shown(&l, &hidden), [(2, 5, 1, true), (3, 4, 2, true)]);
        l.fold(2, 5, false, &mut hidden);
        assert_eq!(hidden, [3, 4]);
        l.fold(3, 4, false, &mut hidden);
        assert_eq!(hidden, [0; 0]);
        // No group reaches from here to there, so there is no line that says it is folded.
        l.fold(2, 4, true, &mut hidden);
        assert_eq!((hidden, l.marks.len()), (vec![2, 3, 4], 0));
    }
    #[test]
    fn a_new_line_belongs_to_the_group_around_it_and_a_moved_one_keeps_its_level() {
        let at = |at| Change {
            row: true,
            at,
            to: None,
            delete: false,
        };
        let mut l = levels(&[0, 1, 1, 0]);
        l.follow(at(3));
        assert_eq!(shown(&l, &[]), [(2, 4, 1, false)]);
        l.follow(at(2));
        assert_eq!(shown(&l, &[]), [(3, 5, 1, false)]);
        l.follow(Change { delete: true, ..at(4) });
        assert_eq!(shown(&l, &[]), [(3, 4, 1, false)]);
        l.follow(Change { to: Some(6), ..at(3) });
        assert_eq!(shown(&l, &[]), [(3, 3, 1, false), (6, 6, 1, false)]);
    }
    #[test]
    fn lines_go_deeper_and_back_without_their_neighbours() {
        let mut l = levels(&[0, 1, 1, 0, 0, 2]);
        l.shift(3, 6, false).unwrap();
        assert_eq!((1..=7).map(|n| l.at(n)).collect::<Vec<_>>(), [0, 1, 2, 1, 1, 3, 0]);
        assert_eq!(l.deepest(), 3);
        l.shift(1, 5, true).unwrap();
        assert_eq!((1..=7).map(|n| l.at(n)).collect::<Vec<_>>(), [0, 0, 1, 0, 0, 3, 0]);
        assert!(l.shift(1, 2, true).is_err());
        assert!(levels(&[7]).shift(1, 1, false).is_err());
    }
    #[test]
    fn very_many_groups_are_not_shown() {
        let mut l = Levels::default();
        for i in 0..RUNS * 2 {
            l.read(i + 1, i + 1, i % 2, false);
        }
        assert!(l.groups(&[]).is_empty() && l.too_many());
        assert!(!levels(&[0, 1]).too_many() && !Levels::default().too_many());
    }
}
