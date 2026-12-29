//! How far the rows and columns of a sheet lie from its corner, as the file says it. The grid on the screen gives every
//! row the same height, so the place and the size of a picture are worked out with these.
use super::{
    edit::{units, Frame, How},
    store::Store,
};

/// Where each line begins, in pixels. A hidden line has no size.
pub struct Lines {
    starts: Vec<f64>,
    /// The size of the lines after the last one, and how many there can be.
    usual: f64,
    most: usize,
}
impl Lines {
    fn new(sizes: impl Iterator<Item = f64>, usual: f64, most: usize) -> Self {
        let mut starts = vec![0.];
        let mut far = 0.;
        for size in sizes.take(most) {
            far += size;
            starts.push(far);
        }
        let usual = if usual > 0. { usual } else { 1. };
        Self { starts, usual, most }
    }
    /// Where a line begins. Lines are counted from 0 here.
    pub fn start(&self, line: usize) -> f64 {
        let past = line.saturating_sub(self.starts.len() - 1);
        self.starts[line.min(self.starts.len() - 1)] + past as f64 * self.usual
    }
    /// How high or wide a line is.
    pub fn size(&self, line: usize) -> f64 {
        self.start(line + 1) - self.start(line)
    }
    /// A place in a line, counted from 1. What says to be past the end of its line is at its end.
    fn at(&self, line: i64, far: i64) -> f64 {
        let line = line.max(1) as usize - 1;
        self.start(line) + (far as f64 / units(1.) as f64).clamp(0., self.size(line))
    }
    /// The line at a distance and how far into it, in the units of drawings.
    fn find(&self, far: f64) -> (i64, i64) {
        let far = far.max(0.);
        let last = self.starts.len() - 1;
        let line = if far >= self.starts[last] {
            last + ((far - self.starts[last]) / self.usual) as usize
        } else {
            // Of several that begin here, only the last has a size.
            self.starts.partition_point(|s| *s <= far) - 1
        };
        if line >= self.most {
            return (self.most as i64, units(self.size(self.most - 1)));
        }
        (line as i64 + 1, units(far - self.start(line)))
    }
    /// The same for the end of something, which is still in the line that it ends with.
    fn end(&self, far: f64) -> (i64, i64) {
        let (line, into) = self.find(far);
        if into > 0 || line == 1 {
            return (line, into);
        }
        let mut before = line as usize - 1;
        while before > 1 && self.size(before - 1) <= 0. {
            before -= 1;
        }
        (before as i64, units(self.size(before - 1)))
    }
    /// How far into its line a place is, from 0 to 1.
    fn part(&self, line: i64, far: i64) -> f64 {
        let size = self.size(line.max(1) as usize - 1);
        if size > 0. {
            (far as f64 / units(size) as f64).clamp(0., 1.)
        } else {
            0.
        }
    }
}
/// Left, top, width and height in pixels.
pub type Area = [f64; 4];
/// A corner as the row and column it is in, counted from 1, and how far into both, from 0 to 1.
pub type Corner = ([usize; 2], [f64; 2]);
pub struct Paper {
    pub rows: Lines,
    pub columns: Lines,
}
impl Paper {
    /// The rows and columns as they are now, also those that moved and are not in the file yet.
    pub fn of(s: &Store) -> Self {
        let hidden = |list: &[usize]| list.iter().copied().collect::<std::collections::HashSet<_>>();
        let (rows, columns) = (hidden(s.hidden_rows()), hidden(s.hidden_columns()));
        let (tall, wide) = s.usual();
        let (down, across) = s.extent();
        let heights = (0..down).map(|r| if rows.contains(&(r + 1)) { 0. } else { s.height(r) });
        let widths = (0..across).map(|c| if columns.contains(&(c + 1)) { 0. } else { s.width(c) });
        Self {
            rows: Lines::new(heights, tall, 1_048_576),
            columns: Lines::new(widths, wide, 16_384),
        }
    }
    pub fn area(&self, place: &Frame) -> Area {
        let [row, column, down, across] = place.from;
        let (x, y) = if place.how == How::Sheet {
            let far = |n: i64| (n as f64 / units(1.) as f64).max(0.);
            (far(across), far(down))
        } else {
            (self.columns.at(column, across), self.rows.at(row, down))
        };
        let (width, height) = match (place.to, place.size) {
            (Some([r, c, d, a]), _) => (self.columns.at(c, a) - x, self.rows.at(r, d) - y),
            (None, Some([w, h])) => (w as f64 / units(1.) as f64, h as f64 / units(1.) as f64),
            (None, None) => (0., 0.),
        };
        [x, y, width.max(0.), height.max(0.)]
    }
    /// The first and the last corner of a place, for the grid on the screen.
    pub fn corners(&self, place: &Frame) -> (Corner, Corner) {
        let [x, y, width, height] = self.area(place);
        let own = |[row, column, down, across]: [i64; 4]| {
            (
                [row.max(1) as usize, column.max(1) as usize],
                [self.rows.part(row, down), self.columns.part(column, across)],
            )
        };
        let found = |(row, down), (column, across)| own([row, column, down, across]);
        let from = match place.how {
            How::Sheet => found(self.rows.find(y), self.columns.find(x)),
            _ => own(place.from),
        };
        let to = match place.to {
            Some(to) => own(to),
            None => found(self.rows.end(y + height), self.columns.end(x + width)),
        };
        (from, to)
    }
    /// A place of this size, written in the way that the picture had before.
    pub fn place(&self, [x, y, width, height]: Area, like: &Frame) -> Frame {
        let ((row, down), (column, across)) = (self.rows.find(y), self.columns.find(x));
        let ((last, low), (end, right)) = (self.rows.end(y + height), self.columns.end(x + width));
        Frame {
            from: [row, column, down, across],
            to: like.to.map(|_| [last.max(row), end.max(column), low, right]),
            size: Some([units(width), units(height)]),
            how: like.how,
        }
    }
    /// The largest place in these cells, with a little room around it, for a picture of this size. A picture that is
    /// smaller than the cells keeps its own size.
    pub fn fitted(&self, [top, left, bottom, right]: [usize; 4], (w, h): (u32, u32)) -> Option<Frame> {
        let (x, y) = (self.columns.start(left - 1), self.rows.start(top - 1));
        let (wide, tall) = (self.columns.start(right) - x, self.rows.start(bottom) - y);
        if wide < 3. || tall < 3. {
            return None;
        }
        let room = |n: f64| if n > 12. { 1. } else { 0. };
        let (dx, dy) = (room(wide), room(tall));
        let scale = ((wide - 2. * dx) / f64::from(w))
            .min((tall - 2. * dy) / f64::from(h))
            .min(1.);
        let (width, height) = ((f64::from(w) * scale).max(1.), (f64::from(h) * scale).max(1.));
        let area = [x + (wide - width) / 2., y + (tall - height) / 2., width, height];
        let new = Frame {
            from: [1; 4],
            to: Some([1; 4]),
            size: None,
            how: How::Both,
        };
        Some(self.place(area, &new))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper() -> Paper {
        // The second row and the third column are hidden.
        Paper {
            rows: Lines::new([20., 0., 40., 20.].into_iter(), 20., 1_048_576),
            columns: Lines::new([64., 100., 0., 50.].into_iter(), 64., 16_384),
        }
    }
    #[test]
    fn a_place_and_its_size_say_the_same_in_both_directions() {
        let p = paper();
        let like = Frame {
            from: [1; 4],
            to: Some([1; 4]),
            size: None,
            how: How::Both,
        };
        for area in [
            [0., 0., 30., 10.],
            [70., 25., 100., 30.],
            [160., 19., 30., 200.],
            [400., 300., 20., 20.],
        ] {
            let place = p.place(area, &like);
            place.check().unwrap();
            for (a, b) in p.area(&place).iter().zip(area) {
                assert!((a - b).abs() < 0.001, "{place:?} {area:?}");
            }
            let own = Frame {
                to: None,
                how: How::Move,
                ..place.clone()
            };
            assert!((p.area(&own)[2] - area[2]).abs() < 0.001);
            let (a, b) = (p.corners(&place), p.corners(&own));
            assert_eq!((a.0, a.1 .0), (b.0, b.1 .0));
        }
        // It ends in the row above the hidden one and not at the start of the next.
        assert_eq!(
            p.place([0., 0., 64., 20.], &like).to,
            Some([1, 1, units(20.), units(64.)])
        );
    }
    #[test]
    fn a_picture_is_fitted_into_its_cells_without_distortion() {
        let p = paper();
        let place = p.fitted([1, 1, 3, 2], (400, 100)).unwrap();
        let [x, y, w, h] = p.area(&place);
        assert!((w / h - 4.).abs() < 0.001 && w > 150. && x >= 0. && x + w <= 164. && y >= 0. && y + h <= 60.);
        // A small one is not blown up.
        let [_, _, w, h] = p.area(&p.fitted([3, 2, 3, 2], (16, 8)).unwrap());
        assert!((w - 16.).abs() < 0.001 && (h - 8.).abs() < 0.001);
        assert!(p.fitted([2, 1, 2, 1], (16, 8)).is_none());
    }
}
