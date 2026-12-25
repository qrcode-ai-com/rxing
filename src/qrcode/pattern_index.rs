//! The patterns found so far, by where they are.

use std::ops::RangeInclusive;

use crate::Point;

/// The side of a square of the image, in pixels.
const SIDE: f32 = 32.0;

/// Patterns filed under every square of the image they reach, so that a point is compared with
/// the patterns near it and not with all those found before it.
///
/// It leaves out only patterns that do not reach the point: whether one of the others matches,
/// and which one is taken, stays with the caller.
pub(super) struct PatternIndex {
    side: f32,
    columns: usize,
    rows: usize,
    squares: Vec<Vec<usize>>,
}

impl PatternIndex {
    /// An index of nothing yet, for an image of `width` × `height` pixels.
    pub(super) fn new(width: u32, height: u32) -> Self {
        #[cfg(not(test))]
        let side = SIDE;
        #[cfg(test)]
        let side = tests::side();
        let count = |length: u32| (length as f32 / side) as usize + 1;
        let (columns, rows) = (count(width), count(height));
        Self {
            side,
            columns,
            rows,
            squares: vec![Vec::new(); columns * rows],
        }
    }

    /// The column and the row of the square that holds `point`, the nearest one if it is outside
    /// the image.
    fn square(&self, point: Point) -> (usize, usize) {
        let at = |at: f32, count: usize| ((at.max(0.0) / self.side) as usize).min(count - 1);
        (at(point.x, self.columns), at(point.y, self.rows))
    }

    /// The columns and the rows of the squares that `reach` pixels around `center` touch, with a
    /// pixel more on each side: positions are rounded.
    fn touched(&self, center: Point, reach: f32) -> (RangeInclusive<usize>, RangeInclusive<usize>) {
        let reach = crate::point(reach + 1.0, reach + 1.0);
        let (first, last) = (self.square(center - reach), self.square(center + reach));
        (first.0..=last.0, first.1..=last.1)
    }

    /// File `pattern`, a number the caller gives it, where it reaches: `reach` pixels around
    /// `center` at most.
    pub(super) fn file(&mut self, pattern: usize, center: Point, reach: f32) {
        let (columns, rows) = self.touched(center, reach);
        for row in rows {
            for column in columns.clone() {
                self.squares[row * self.columns + column].push(pattern);
            }
        }
    }

    /// File `pattern` again, which moved or changed its reach.
    pub(super) fn refile(&mut self, pattern: usize, old: (Point, f32), new: (Point, f32)) {
        let (columns, rows) = self.touched(old.0, old.1);
        if (columns.clone(), rows.clone()) == self.touched(new.0, new.1) {
            return;
        }
        for row in rows {
            for column in columns.clone() {
                self.squares[row * self.columns + column].retain(|own| *own != pattern);
            }
        }
        self.file(pattern, new.0, new.1);
    }

    /// The patterns that may reach `point`, in no order.
    pub(super) fn near(&self, point: Point) -> &[usize] {
        let (column, row) = self.square(point);
        let near = &self.squares[row * self.columns + column];
        #[cfg(test)]
        tests::count(near.len());
        near
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::cell::Cell;

    use super::PatternIndex;
    use crate::common::BitMatrix;
    use crate::{Point, point};

    thread_local! {
        static SIDE: Cell<f32> = const { Cell::new(super::SIDE) };
        static COMPARED: Cell<usize> = const { Cell::new(0) };
    }

    /// The side of the squares of an index made now.
    pub(super) fn side() -> f32 {
        SIDE.get()
    }

    /// Count `patterns` compared with one that was just seen.
    pub(in crate::qrcode) fn count(patterns: usize) {
        COMPARED.set(COMPARED.get() + patterns);
    }

    /// The patterns compared while `run` ran, and what it gave.
    pub(in crate::qrcode) fn compared<T>(run: impl FnOnce() -> T) -> (usize, T) {
        COMPARED.set(0);
        let given = run();
        (COMPARED.get(), given)
    }

    /// `run` with one square for the whole image: each pattern is compared with all those found
    /// before it.
    pub(in crate::qrcode) fn undivided<T>(run: impl FnOnce() -> T) -> T {
        SIDE.set(f32::INFINITY);
        let given = run();
        SIDE.set(super::SIDE);
        given
    }

    /// Draw a finder pattern of `module` pixels a module, its corner at (`left`, `top`).
    pub(in crate::qrcode) fn draw(page: &mut BitMatrix, module: u32, left: u32, top: u32) {
        for y in 0..7 * module {
            for x in 0..7 * module {
                let (column, row) = (x / module, y / module);
                let ring = column.min(row).min(6 - column).min(6 - row);
                let (x, y) = (left + x, top + y);
                if x >= page.width() || y >= page.height() {
                    continue;
                }
                if ring == 1 {
                    page.unset(x, y);
                } else {
                    page.set(x, y);
                }
            }
        }
    }

    /// A page of `side` × `side` pixels covered with finder patterns of one pixel a module.
    pub(in crate::qrcode) fn page_of_patterns(side: u32) -> BitMatrix {
        let mut page = BitMatrix::new(side, side).unwrap();
        for top in (1..side - 7).step_by(9) {
            for left in (1..side - 7).step_by(9) {
                draw(&mut page, 1, left, top);
            }
        }
        page
    }

    /// A page of finder patterns of any size, drawn anywhere, some over others.
    pub(in crate::qrcode) fn mixed_page(seed: u64) -> BitMatrix {
        let mut next = numbers(seed);
        let mut page = BitMatrix::new(400, 300).unwrap();
        for _ in 0..60 + next(200) as u32 {
            let module = 1 + next(6) as u32 * u32::from(next(3) < 1.0);
            draw(&mut page, module, next(395) as u32, next(295) as u32);
        }
        page
    }

    /// Numbers below the one asked, the same for one `seed`.
    pub(in crate::qrcode) fn numbers(seed: u64) -> impl FnMut(u32) -> f32 {
        let mut state = 0x2545_F491_4F6C_DD1D_u64 ^ (seed << 20);
        move |below| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 40) as f32 / (1_u32 << 24) as f32 * below as f32
        }
    }

    #[test]
    fn a_pattern_that_reaches_a_point_is_near_it() {
        let mut next = numbers(1);
        let mut index = PatternIndex::new(300, 200);
        let mut filed: Vec<(Point, f32)> = Vec::new();
        let (mut near, mut reached) = (0, 0);
        for turn in 0..2_000 {
            let new = (point(next(301), next(201)), next(20));
            if turn % 3 == 2 {
                let moved = next(filed.len() as u32) as usize;
                index.refile(moved, filed[moved], new);
                filed[moved] = new;
            } else {
                index.file(filed.len(), new.0, new.1);
                filed.push(new);
            }
            let asked = point(next(301), next(201));
            let found = index.near(asked);
            near += found.len();
            for (at, (center, reach)) in filed.iter().enumerate() {
                let times = found.iter().filter(|own| **own == at).count();
                assert!(times <= 1, "{at} is filed {times} times in one square");
                let away = (*center - asked).abs();
                if away.x <= *reach && away.y <= *reach {
                    assert_eq!(times, 1, "{at} reaches {asked:?}");
                    reached += 1;
                }
            }
        }
        // most of those that do not reach the point are left out
        assert!(reached > 1_000, "{reached} reached");
        assert!(near < 10 * reached, "{near} near, {reached} reached");
    }
}
