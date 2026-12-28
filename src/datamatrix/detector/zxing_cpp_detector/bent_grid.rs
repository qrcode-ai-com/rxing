//! A grid for a symbol whose sides are bent, as those of a label around a bottle.
//!
//! The grid of [`detect`](super::detect) lies between four corners, with straight sides. On a round
//! surface the sides of a symbol bend and its modules get narrower to one end: the corners are
//! right, and the straight grid leaves the modules in between.
//!
//! This one starts from the pixels traced along the sides. The modules of the two dotted sides are
//! counted, and a curve goes through the places where they begin and end. The two solid sides take
//! the same shapes; then the four sides are set again on the edges that the image shows near them.
//! The modules lie between the four curves.
//!
//! Written for this crate: the sides come from the detector, and nothing here comes from another
//! decoder.
// SPDX-License-Identifier: Apache-2.0

use std::ops::{Add, Mul, Sub};

use crate::{Point, common::BitMatrix, datamatrix::detector::DatamatrixDetectorResult};

/// The part of the border, solid and dotted, that has to be as a symbol draws it for the modules to
/// be decoded.
const BORDER_AGREEMENT: f64 = 0.9;

/// The modules along a side.
const MODULES: std::ops::RangeInclusive<usize> = 8..=144;

/// The symbols of an image that are kept for a bent grid. A symbol is traced a few times at most, from
/// one side and from another; a pattern may look like the sides of many.
pub(crate) const MOST_TRIED: usize = 16;

/// The grids of the symbols traced, each laid when it is asked for.
pub(crate) fn bent_grids(
    traced: &[TracedSymbol],
    image: &BitMatrix,
) -> impl Iterator<Item = DatamatrixDetectorResult> {
    traced.iter().filter_map(|symbol| symbol.bent_grid(image))
}

/// A symbol as its sides were traced.
pub(crate) struct TracedSymbol {
    /// Where the lines through the sides cross: top left, top right, bottom right, bottom left.
    pub(crate) corners: [Point; 4],
    /// The light pixels along the solid sides.
    pub(crate) left: Vec<Point>,
    pub(crate) bottom: Vec<Point>,
    /// The light pixels beside the dark modules of the dotted sides, from the solid side on.
    pub(crate) top: Vec<Point>,
    pub(crate) right: Vec<Point>,
}

impl TracedSymbol {
    /// The modules between the bent sides, when nine tenths of the border are as they should be.
    fn bent_grid(&self, image: &BitMatrix) -> Option<DatamatrixDetectorResult> {
        let corners = self.corners.map(V::from);
        let [top_left, top_right, bottom_right, bottom_left] = corners;
        let inside = top_left.middle(bottom_right);
        let bottom_left = self.solid_corner(bottom_left, inside)?;

        let tops = DottedSide::both_counts(&self.top, inside, [top_left, top_right]);
        let rights = DottedSide::both_counts(&self.right, inside, [bottom_right, top_right]);
        let mut best: Option<(f64, BentGrid)> = None;
        for top in tops.iter().flatten() {
            for right in rights.iter().flatten() {
                for (width, height) in sizes(top.modules, right.modules) {
                    let grid = BentGrid::new(top, right, bottom_left, width, height);
                    if let Some(found) = grid.on_the_edges(image)
                        && best.is_none_or(|best| found.0 > best.0)
                    {
                        best = Some(found);
                    }
                }
            }
        }

        let (agreement, grid) = best?;
        if agreement < BORDER_AGREEMENT {
            return None;
        }
        let corners = grid.corners.map(Point::from).to_vec();
        Some(DatamatrixDetectorResult::new(grid.modules(image)?, corners))
    }

    /// The corner of the two solid sides, at the edge of the dark: where the lines through the
    /// nearer part of each side cross.
    fn solid_corner(&self, corner: V, inside: V) -> Option<V> {
        let near = |side: &[Point]| {
            let away = |point: &V| (*point - corner).length();
            let points = side.iter().copied().map(V::from);
            let farthest = points.clone().map(|point| away(&point)).fold(0.0, f64::max);
            let near = 1.5..0.4 * farthest;
            straight_line(
                &points
                    .filter(|point| near.contains(&away(point)))
                    .collect::<Vec<_>>(),
            )
        };
        let (left, bottom) = (near(&self.left)?, near(&self.bottom)?);
        let mut corner = crossing(left, bottom)?;
        // from the middle of the light pixels to the edge
        for (_, way) in [left, bottom] {
            let inward = if way.dot(inside - corner) > 0.0 {
                0.5
            } else {
                -0.5
            };
            corner = corner + way * inward;
        }
        Some(corner)
    }
}

/// The sizes to try for a symbol with so many modules along its top and its right side. No symbol
/// has two sides that differ by less than ten: one of the two counts is wrong, and it is a square.
fn sizes(top: usize, right: usize) -> impl Iterator<Item = (usize, usize)> {
    let square = top != right && top.abs_diff(right) < 10;
    let first = if square { (top, top) } else { (top, right) };
    [Some(first), square.then_some((right, right))]
        .into_iter()
        .flatten()
}

/// A place in the image, or the way from one to another.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct V {
    x: f64,
    y: f64,
}

impl V {
    fn dot(self, other: V) -> f64 {
        self.x * other.x + self.y * other.y
    }

    fn cross(self, other: V) -> f64 {
        self.x * other.y - self.y * other.x
    }

    fn length(self) -> f64 {
        self.x.hypot(self.y)
    }

    fn middle(self, other: V) -> V {
        (self + other) * 0.5
    }
}

impl Add for V {
    type Output = V;

    fn add(self, other: V) -> V {
        V {
            x: self.x + other.x,
            y: self.y + other.y,
        }
    }
}

impl Sub for V {
    type Output = V;

    fn sub(self, other: V) -> V {
        self + other * -1.0
    }
}

impl Mul<f64> for V {
    type Output = V;

    fn mul(self, by: f64) -> V {
        V {
            x: self.x * by,
            y: self.y * by,
        }
    }
}

impl From<Point> for V {
    fn from(point: Point) -> V {
        V {
            x: point.x.into(),
            y: point.y.into(),
        }
    }
}

impl From<V> for Point {
    fn from(place: V) -> Point {
        Point::new(place.x as f32, place.y as f32)
    }
}

/// Whether the image is dark there; nothing outside it.
fn is_dark(image: &BitMatrix, at: V) -> Option<bool> {
    let within = (0.0..f64::from(image.width())).contains(&at.x)
        && (0.0..f64::from(image.height())).contains(&at.y);
    within.then(|| image.get(at.x as u32, at.y as u32))
}

/// The straight line nearest to some points: a place on it and its way, one pixel long.
fn straight_line(points: &[V]) -> Option<(V, V)> {
    if points.len() < 3 {
        return None;
    }
    let sum = points.iter().fold(V::default(), |sum, point| sum + *point);
    let mean = sum * (1.0 / points.len() as f64);
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for point in points {
        let V { x, y } = *point - mean;
        xx += x * x;
        xy += x * y;
        yy += y * y;
    }
    let (y, x) = (0.5 * (2.0 * xy).atan2(xx - yy)).sin_cos();
    Some((mean, V { x, y }))
}

/// Where two lines cross, unless they go nearly the same way.
fn crossing((a, a_way): (V, V), (b, b_way): (V, V)) -> Option<V> {
    let turn = a_way.cross(b_way);
    (turn.abs() >= 0.2 * a_way.length() * b_way.length())
        .then(|| a + a_way * ((b - a).cross(b_way) / turn))
}

/// The middle one of some values, the lesser of the two in the middle.
fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    values.get(values.len().saturating_sub(1) / 2).copied()
}

/// A bent line, by a polynomial of the third degree: from its start at 0 to its end at 1.
#[derive(Clone, Copy, Debug)]
struct Curve([V; 4]);

impl Curve {
    fn at(&self, t: f64) -> V {
        let [a, b, c, d] = self.0;
        a + (b + (c + d * t) * t) * t
    }

    /// The line that touches the curve there.
    fn line_at(&self, t: f64) -> (V, V) {
        let [_, b, c, d] = self.0;
        (self.at(t), b + (c * 2.0 + d * (3.0 * t)) * t)
    }

    /// The same curve from its end to its start.
    fn reversed(&self) -> Curve {
        let [a, b, c, d] = self.0;
        Curve([
            a + b + c + d,
            (b + c * 2.0 + d * 3.0) * -1.0,
            c + d * 3.0,
            d * -1.0,
        ])
    }

    /// The same shape, turned and scaled so that what went from `from` to `to` goes from `start` to
    /// `end`.
    fn carried(&self, [from, to]: [V; 2], [start, end]: [V; 2]) -> Curve {
        let (old, new) = (to - from, end - start);
        let scale = 1.0 / old.dot(old);
        let (cos, sin) = (new.dot(old) * scale, old.cross(new) * scale);
        let turned = |way: V| V {
            x: way.x * cos - way.y * sin,
            y: way.x * sin + way.y * cos,
        };
        let [a, b, c, d] = self.0;
        Curve([start + turned(a - from), turned(b), turned(c), turned(d)])
    }

    /// The same curve with its two ends moved there.
    fn between(&self, start: V, end: V) -> Curve {
        let (from, to) = (start - self.at(0.0), end - self.at(1.0));
        let [a, b, c, d] = self.0;
        Curve([a + from, b + (to - from), c, d])
    }

    /// The curve nearest to some places, each with how far along the curve it is.
    fn through(places: &[(f64, V)]) -> Option<Curve> {
        // the normal equations of the least squares, solved for x and for y at once
        let mut rows = [([0.0; 4], V::default()); 4];
        for &(t, place) in places {
            let powers = [1.0, t, t * t, t * t * t];
            for (row, power) in rows.iter_mut().zip(powers) {
                for (sum, other) in row.0.iter_mut().zip(powers) {
                    *sum += power * other;
                }
                row.1 = row.1 + place * power;
            }
        }
        for i in 0..4 {
            let largest =
                (i..4).max_by(|&a, &b| rows[a].0[i].abs().total_cmp(&rows[b].0[i].abs()))?;
            rows.swap(i, largest);
            let pivot = rows[i];
            if pivot.0[i].abs() < 1e-12 {
                return None;
            }
            for (_, row) in rows.iter_mut().enumerate().filter(|(j, _)| *j != i) {
                let share = row.0[i] / pivot.0[i];
                for (value, other) in row.0.iter_mut().zip(pivot.0) {
                    *value -= share * other;
                }
                row.1 = row.1 - pivot.1 * share;
            }
        }
        Some(Curve(std::array::from_fn(|i| {
            rows[i].1 * (1.0 / rows[i].0[i])
        })))
    }

    /// The same without the places that lie far from the others' curve: more than `near` pixels, and
    /// more than two and a half times as far as half of them. At least `least` places are kept.
    fn through_most(mut places: Vec<(f64, V)>, near: f64, least: usize) -> Option<Curve> {
        let mut curve = Curve::through(&places)?;
        for _ in 0..2 {
            let off = |(t, place): &(f64, V)| (*place - curve.at(*t)).length();
            let limit = near.max(2.5 * median(places.iter().map(off).collect())?);
            let kept: Vec<_> = places.iter().filter(|p| off(p) <= limit).copied().collect();
            if kept.len() == places.len() || kept.len() < least {
                break;
            }
            places = kept;
            curve = Curve::through(&places)?;
        }
        Some(curve)
    }
}

/// A dotted side, dark and light modules in turn: the curve through where they begin and end, from
/// the solid side on, and how many they are.
struct DottedSide {
    curve: Curve,
    modules: usize,
}

/// How the modules that were not seen are counted, from the steps between those that were.
#[derive(Clone, Copy)]
enum Count {
    /// Against the steps beside each one: modules may get narrower along the side.
    Beside,
    /// Against one of the shorter steps: many modules may be missing.
    Alike,
}

impl DottedSide {
    fn both_counts(points: &[Point], inside: V, corners: [V; 2]) -> [Option<DottedSide>; 2] {
        [Count::Beside, Count::Alike].map(|count| DottedSide::new(points, inside, corners, count))
    }

    /// `points`: the light pixels beside its dark modules; `inside`: a place in the symbol;
    /// `corners`: its two ends, past which the pixels are those of another side.
    fn new(points: &[Point], inside: V, corners: [V; 2], count: Count) -> Option<DottedSide> {
        let side = corners[1] - corners[0];
        let length = side.length();
        let points: Vec<V> = points
            .iter()
            .copied()
            .map(V::from)
            .filter(|point| {
                let along = (*point - corners[0]).dot(side) / length;
                along > -1.0 && along < length + 0.5
            })
            .collect();
        let way = *points.last()? - *points.first()?;
        if way.length() < 8.0 {
            return None;
        }
        let way = way * (1.0 / way.length());
        // from one pixel to the next along the side
        let pixel = 1.0 / way.x.abs().max(way.y.abs());
        let inward = V {
            x: -way.y,
            y: way.x,
        };
        let inward = inward * inward.dot(inside - points[0]).signum();

        let dark = dark_modules(&points, way, pixel);
        if dark.len() < 4 {
            return None;
        }
        let places = counted(&dark, way, count)?;
        let modules = 2 * places.last()? + 2;
        if !MODULES.contains(&modules) {
            return None;
        }
        // from the middle of the light pixels to the edge of the dark ones, along and across
        let along = way * (0.5 * pixel);
        let edges = places.iter().zip(&dark).flat_map(|(place, [first, last])| {
            let part = |module: usize| module as f64 / modules as f64;
            [
                (part(2 * place), *first - along + inward * 0.5),
                (part(2 * place + 1), *last + along + inward * 0.5),
            ]
        });
        Some(DottedSide {
            curve: Curve::through_most(edges.collect(), 1.0, 7)?,
            modules,
        })
    }
}

/// The first and the last pixel beside each dark module of a dotted side. `way` goes along the side,
/// one pixel in the image being `pixel` long on it.
fn dark_modules(points: &[V], way: V, pixel: f64) -> Vec<[V; 2]> {
    let mut dark: Vec<[V; 2]> = Vec::new();
    for &point in points {
        match dark.last_mut() {
            Some([_, last]) if (point - *last).dot(way) <= 1.4 * pixel => {
                if (point - *last).dot(way) > 0.0 {
                    *last = point;
                }
            }
            _ => dark.push([point, point]),
        }
    }
    // half of them would be specks: this is no side of a symbol
    if dark.len() > *MODULES.end() {
        return Vec::new();
    }

    // a light speck in a dark module, or a dark one in a light module: far narrower than the others.
    // A module between two missing ones has light of three modules on its sides, and is no speck
    let narrow = |widths: &[f64], mut among: std::ops::Range<usize>| {
        among.find(|&i| {
            let beside = i.saturating_sub(2)..(i + 3).min(widths.len());
            let others = beside.filter(|j| *j != i).map(|j| widths[j]);
            median(others.collect()).is_some_and(|others| widths[i] < 0.3 * others)
        })
    };
    loop {
        let light: Vec<f64> = dark
            .windows(2)
            .map(|pair| (pair[1][0] - pair[0][1]).dot(way) / pixel - 1.0)
            .collect();
        if let Some(i) = narrow(&light, 0..light.len()) {
            dark[i][1] = dark[i + 1][1];
            dark.remove(i + 1);
            continue;
        }
        let widths: Vec<f64> = dark
            .iter()
            .map(|[first, last]| (*last - *first).dot(way) / pixel + 1.0)
            .collect();
        // the first and the last may be cut
        match narrow(&widths, 1..widths.len().saturating_sub(1)) {
            Some(i) => dark.remove(i),
            None => return dark,
        };
    }
}

/// Which dark module of the side each one seen is, from 0 on: one that was not seen leaves a longer
/// step. Nothing for [`Count::Alike`] when no module is missing, as [`Count::Beside`] says the same.
fn counted(dark: &[[V; 2]], way: V, count: Count) -> Option<Vec<usize>> {
    let steps: Vec<f64> = dark
        .windows(2)
        .map(|pair| (pair[1][0] - pair[0][0] + pair[1][1] - pair[0][1]).dot(way) / 2.0)
        .collect();
    let mut sorted = steps.clone();
    sorted.sort_by(f64::total_cmp);
    let shorter = *sorted.get(steps.len() / 3)?;

    let mut places = vec![0];
    for (i, step) in steps.iter().enumerate() {
        let one = match count {
            Count::Alike => shorter,
            Count::Beside => {
                let first = i.saturating_sub(1).min(steps.len().saturating_sub(3));
                median(steps.iter().skip(first).take(3).copied().collect())?
            }
        };
        places.push(places[i] + (step / one).round().max(1.0) as usize);
    }
    let missing = places.last()? + 1 > places.len();
    (missing || matches!(count, Count::Beside)).then_some(places)
}

/// The modules between four bent sides.
#[derive(Clone, Copy)]
struct BentGrid {
    /// From left to right.
    top: Curve,
    bottom: Curve,
    /// From top to bottom.
    left: Curve,
    right: Curve,
    /// Where the sides cross: top left, top right, bottom right, bottom left.
    corners: [V; 4],
    width: usize,
    height: usize,
}

impl BentGrid {
    /// The solid sides have the shapes of the dotted ones they face.
    fn new(
        top: &DottedSide,
        right: &DottedSide,
        bottom_left: V,
        width: usize,
        height: usize,
    ) -> BentGrid {
        let (top, right) = (top.curve, right.curve);
        let (top_left, bottom_right) = (top.at(0.0), right.at(0.0));
        let top_right = top.at(1.0).middle(right.at(1.0));
        BentGrid {
            top,
            bottom: top.carried([top_left, top_right], [bottom_left, bottom_right]),
            left: right
                .carried([bottom_right, top_right], [bottom_left, top_left])
                .reversed(),
            right: right.reversed(),
            corners: [top_left, top_right, bottom_right, bottom_left],
            width,
            height,
        }
        .joined()
    }

    /// The same grid, each side going from one corner to the next: from where it crosses one of its
    /// neighbours to where it crosses the other.
    fn joined(&self) -> BentGrid {
        let corner = |a: &Curve, s: f64, b: &Curve, t: f64| {
            let (a, b) = (a.line_at(s), b.line_at(t));
            crossing(a, b).unwrap_or_else(|| a.0.middle(b.0))
        };
        let top_left = corner(&self.top, 0.0, &self.left, 0.0);
        let top_right = corner(&self.top, 1.0, &self.right, 0.0);
        let bottom_right = corner(&self.bottom, 1.0, &self.right, 1.0);
        let bottom_left = corner(&self.bottom, 0.0, &self.left, 1.0);
        BentGrid {
            top: self.top.between(top_left, top_right),
            bottom: self.bottom.between(bottom_left, bottom_right),
            left: self.left.between(top_left, bottom_left),
            right: self.right.between(top_right, bottom_right),
            corners: [top_left, top_right, bottom_right, bottom_left],
            ..*self
        }
    }

    /// The place that lies so many modules from the left side and from the top one: between the four
    /// sides, as a Coons patch does.
    fn at(&self, across: f64, down: f64) -> V {
        let (u, v) = (across / self.width as f64, down / self.height as f64);
        let [top_left, top_right, bottom_right, bottom_left] = self.corners;
        let sides = self.top.at(u) * (1.0 - v)
            + self.bottom.at(u) * v
            + self.left.at(v) * (1.0 - u)
            + self.right.at(v) * u;
        let corners = (top_left * (1.0 - u) + top_right * u) * (1.0 - v)
            + (bottom_left * (1.0 - u) + bottom_right * u) * v;
        sides - corners
    }

    fn is_dark(&self, image: &BitMatrix, x: usize, y: usize) -> Option<bool> {
        is_dark(image, self.at(x as f64 + 0.5, y as f64 + 0.5))
    }

    /// The part of the border that is as it should be: dark along the left and the bottom, dark and
    /// light in turn along the top and the right. Nothing when a part of it is out of the image.
    fn agreement(&self, image: &BitMatrix) -> Option<f64> {
        let (last_x, last_y) = (self.width - 1, self.height - 1);
        let across = (0..self.width).flat_map(|x| [(x, 0, x % 2 == 0), (x, last_y, true)]);
        let down = (1..last_y).flat_map(|y| [(0, y, true), (last_x, y, (last_y - y) % 2 == 0)]);
        let (mut right, mut all) = (0, 0);
        for (x, y, dark) in across.chain(down) {
            right += usize::from(self.is_dark(image, x, y)? == dark);
            all += 1;
        }
        Some(f64::from(right as u32) / f64::from(all))
    }

    fn modules(&self, image: &BitMatrix) -> Option<BitMatrix> {
        let mut modules = BitMatrix::new(self.width as u32, self.height as u32).ok()?;
        for y in 0..self.height {
            for x in 0..self.width {
                if self.is_dark(image, x, y)? {
                    modules.set(x as u32, y as u32);
                }
            }
        }
        Some(modules)
    }

    /// The grid set on the edges of the image, again and again while its border gets no worse, and
    /// the part of its border that is as it should be.
    fn on_the_edges(self, image: &BitMatrix) -> Option<(f64, BentGrid)> {
        let mut best = self.agreement(image).map(|agreement| (agreement, self));
        let mut grid = self;
        for _ in 0..3 {
            let Some(next) = grid.moved_to_the_edges(image) else {
                break;
            };
            let Some(agreement) = next.agreement(image) else {
                break;
            };
            if best.is_some_and(|best| best.0 > agreement) {
                break;
            }
            best = Some((agreement, next));
            grid = next;
        }
        best
    }

    /// Each side through the edges that the image shows within one module of it.
    fn moved_to_the_edges(&self, image: &BitMatrix) -> Option<BentGrid> {
        let (width, height) = (self.width as f64, self.height as f64);
        // the edges nearest to so many modules, across at a given height and down at a given place
        let across = |near: f64, down: f64, edge: Edge| {
            nearest_edge(image, near, edge, |across| self.at(across, down))
        };
        let down = |across: f64, near: f64, edge: Edge| {
            nearest_edge(image, near, edge, |down| self.at(across, down))
        };

        // the dotted sides: the outer edge of each dark module, then its two ends
        let mut top = Vec::new();
        for x in (0..self.width).step_by(2).map(|x| x as f64) {
            let Some(edge) = down(x + 0.5, 0.0, Edge::Dark) else {
                continue;
            };
            top.push(((x + 0.5) / width, self.at(x + 0.5, edge)));
            for (end, kind) in [(x, Edge::Dark), (x + 1.0, Edge::Light)] {
                if end > 0.0
                    && let Some(found) = across(end, edge + 0.5, kind)
                {
                    top.push((end / width, self.at(found, edge)));
                }
            }
        }
        let mut right = Vec::new();
        for y in (0..self.height).rev().step_by(2).map(|y| y as f64) {
            let Some(edge) = across(width, y + 0.5, Edge::Light) else {
                continue;
            };
            right.push(((y + 0.5) / height, self.at(edge, y + 0.5)));
            for (end, kind) in [(y, Edge::Dark), (y + 1.0, Edge::Light)] {
                if end < height
                    && let Some(found) = down(edge - 0.5, end, kind)
                {
                    right.push((end / height, self.at(edge, found)));
                }
            }
        }
        let bottom = (0..self.width).map(|x| x as f64 + 0.5).filter_map(|x| {
            let edge = down(x, height, Edge::Light)?;
            Some((x / width, self.at(x, edge)))
        });
        let left = (0..self.height).map(|y| y as f64 + 0.5).filter_map(|y| {
            let edge = across(0.0, y, Edge::Dark)?;
            Some((y / height, self.at(edge, y)))
        });

        // a side with too few edges stays where it was
        let through = |side: Curve, edges: Vec<(f64, V)>| {
            if edges.len() < 5 {
                Some(side)
            } else {
                Curve::through_most(edges, 0.7, 5)
            }
        };
        Some(
            BentGrid {
                top: through(self.top, top)?,
                bottom: through(self.bottom, bottom.collect())?,
                left: through(self.left, left.collect())?,
                right: through(self.right, right)?,
                ..*self
            }
            .joined(),
        )
    }
}

/// Where a line enters the dark, or the light.
#[derive(Clone, Copy, PartialEq)]
enum Edge {
    Dark,
    Light,
}

/// The edge of that kind nearest to `near` on a line of the grid, within one module of it.
fn nearest_edge(image: &BitMatrix, near: f64, edge: Edge, line: impl Fn(f64) -> V) -> Option<f64> {
    let enters = edge == Edge::Dark;
    let mut nearest: Option<f64> = None;
    let mut before = None;
    for tenth in -9..=9 {
        let at = near + f64::from(tenth) * 0.1;
        let dark = is_dark(image, line(at));
        let found = at - 0.05;
        if before == Some(!enters)
            && dark == Some(enters)
            && nearest.is_none_or(|nearest| (found - near).abs() < (nearest - near).abs())
        {
            nearest = Some(found);
        }
        before = dark;
    }
    nearest
}

#[cfg(test)]
mod tests {
    use super::{Count, Curve, MOST_TRIED, V, bent_grids, counted, dark_modules, sizes};
    use crate::common::{BitMatrix, DetectorRXingResult};
    use crate::datamatrix::detector::zxing_cpp_detector::detect_traced;

    const RIGHT: V = V { x: 1.0, y: 0.0 };

    fn close(a: V, b: V) -> bool {
        (a - b).length() < 1e-6
    }

    fn bent() -> Curve {
        Curve([(3.0, 40.0), (90.0, -12.0), (-7.0, 30.0), (5.0, -9.0)].map(|(x, y)| V { x, y }))
    }

    /// The pixels beside dark modules that start and end there.
    fn beside(modules: &[(i32, i32)]) -> Vec<V> {
        let pixels = modules.iter().flat_map(|(first, last)| *first..=*last);
        pixels
            .map(|x| V {
                x: f64::from(x),
                y: 7.0,
            })
            .collect()
    }

    fn found(modules: &[(i32, i32)]) -> Vec<(i32, i32)> {
        let dark = dark_modules(&beside(modules), RIGHT, 1.0);
        dark.iter()
            .map(|[first, last]| (first.x as i32, last.x as i32))
            .collect()
    }

    /// The border of a square symbol, six pixels a module, nothing in it. `missing`: the dark modules
    /// that the two dotted sides do not show, counted from the solid side.
    fn border(modules: u32, missing: &[u32]) -> BitMatrix {
        let (first, last) = (12, 6 + 6 * modules);
        let mut image = BitMatrix::new(last + 18, last + 18).unwrap();
        for i in 0..modules {
            image.setRegion(first, first + 6 * i, 6, 6).unwrap();
            image.setRegion(first + 6 * i, last, 6, 6).unwrap();
            if i % 2 == 0 && !missing.contains(&i) {
                image.setRegion(first + 6 * i, first, 6, 6).unwrap();
                image.setRegion(last, last - 6 * i, 6, 6).unwrap();
            }
        }
        image
    }

    #[test]
    fn the_first_symbols_traced_are_kept_alone() {
        let one = border(12, &[]);
        let side = one.width();
        // a column of eighty symbols, far more than are kept
        let mut image = BitMatrix::new(side, 80 * side).unwrap();
        for y in 0..image.height() {
            for x in 0..side {
                if one.get(x, y % side) {
                    image.set(x, y);
                }
            }
        }
        let (_, traced) = detect_traced(&image, true, true).unwrap();
        assert_eq!(traced.len(), MOST_TRIED);
        let grids: Vec<_> = bent_grids(&traced, &image).collect();
        assert_eq!(grids.len(), MOST_TRIED);
        for grid in grids {
            let grid = grid.getBits();
            assert_eq!((grid.width(), grid.height()), (12, 12));
            assert!(
                (0..12)
                    .all(|i| grid.get(0, i) && grid.get(i, 11) && grid.get(i, 0) == (i % 2 == 0))
            );
        }
    }

    #[test]
    fn a_grid_needs_nine_tenths_of_its_border() {
        let image = border(12, &[]);
        let (_, traced) = detect_traced(&image, false, true).unwrap();
        // light modules in the solid sides, which are dark: so many of the 44 of the border are wrong
        let wrong = [(3, 11), (0, 4), (6, 11), (0, 8), (9, 11)];
        let grids = |wrong: &[(u32, u32)]| {
            let mut image = image.clone();
            for (x, y) in wrong {
                for i in 0..36 {
                    image.unset(12 + 6 * x + i % 6, 12 + 6 * y + i / 6);
                }
            }
            bent_grids(&traced, &image).count()
        };
        assert!(grids(&wrong[..4]) > 0);
        assert_eq!(grids(&wrong), 0);
    }

    #[test]
    fn a_grid_is_laid_where_modules_are_missing() {
        // one module seen between two missing ones: half of the steps beside each other are long
        let image = border(20, &[2, 6]);
        let (_, traced) = detect_traced(&image, false, true).unwrap();
        let sizes = bent_grids(&traced, &image).map(|grid| {
            let grid = grid.getBits();
            (grid.width(), grid.height())
        });
        assert_eq!(sizes.collect::<Vec<_>>().first(), Some(&(20, 20)));
    }

    #[test]
    fn a_curve_is_found_again_from_places_on_it() {
        let curve = bent();
        let mut places: Vec<_> = (0..=20)
            .map(|i| f64::from(i) / 20.0)
            .map(|t| (t, curve.at(t)))
            .collect();
        // two places far from it change nothing
        places[4].1.y += 9.0;
        places[13].1.x -= 6.0;
        let again = Curve::through_most(places, 1.0, 7).unwrap();
        assert!(
            (0..=10)
                .map(|i| f64::from(i) / 10.0)
                .all(|t| close(again.at(t), curve.at(t)))
        );
        // four places are needed
        let few = [0.0, 0.5, 1.0].map(|t| (t, curve.at(t)));
        assert!(Curve::through(&few).is_none());
    }

    #[test]
    fn a_curve_is_carried_and_turned_round_whole() {
        let curve = bent();
        let (start, end) = (V { x: 10.0, y: 200.0 }, V { x: 10.0, y: 260.0 });
        let carried = curve.carried([curve.at(0.0), curve.at(1.0)], [start, end]);
        assert!(close(carried.at(0.0), start) && close(carried.at(1.0), end));
        let scale = (end - start).length() / (curve.at(1.0) - curve.at(0.0)).length();
        for t in [0.2, 0.5, 0.9] {
            let (before, after) = (curve.at(t) - curve.at(0.0), carried.at(t) - start);
            assert!((after.length() - scale * before.length()).abs() < 1e-6);
            assert!(close(curve.reversed().at(t), curve.at(1.0 - t)));
        }
    }

    #[test]
    fn a_speck_makes_no_module() {
        let modules = [(0, 9), (20, 29), (40, 49), (60, 69), (80, 89)];
        assert_eq!(found(&modules), modules);
        // one light module, the others of three
        let missing = [
            (0, 9),
            (40, 49),
            (80, 89),
            (100, 109),
            (140, 149),
            (180, 189),
        ];
        assert_eq!(found(&missing), missing);
        // a light pixel in the second module, a dark one between the third and the fourth
        let specks = [
            (0, 9),
            (20, 23),
            (25, 29),
            (40, 49),
            (54, 54),
            (60, 69),
            (80, 89),
        ];
        assert_eq!(found(&specks), modules);
        // the first module cut by the corner stays
        let cut = [(8, 9), (20, 29), (40, 49), (60, 69), (80, 89)];
        assert_eq!(found(&cut), cut);
        // more dark places than the longest side has modules
        let many: Vec<_> = (0..145).map(|i| (i * 20, i * 20 + 9)).collect();
        assert_eq!(found(&many), []);
    }

    #[test]
    fn a_missing_module_leaves_its_place() {
        let places = |modules: &[(i32, i32)], count| {
            counted(&dark_modules(&beside(modules), RIGHT, 1.0), RIGHT, count)
        };
        let at = |starts: &[i32]| starts.iter().map(|x| (*x, x + 5)).collect::<Vec<_>>();
        let regular = at(&[0, 12, 24, 36, 48, 60]);
        assert_eq!(
            places(&regular, Count::Beside),
            Some(vec![0, 1, 2, 3, 4, 5])
        );
        assert_eq!(places(&regular, Count::Alike), None);
        let one_missing = at(&[0, 12, 24, 48, 60, 72]);
        assert_eq!(
            places(&one_missing, Count::Beside),
            Some(vec![0, 1, 2, 4, 5, 6])
        );
        // narrower and narrower, and none is missing
        let narrower = [
            (0, 9),
            (20, 28),
            (38, 45),
            (53, 58),
            (65, 69),
            (74, 77),
            (81, 83),
        ];
        assert_eq!(
            places(&narrower, Count::Beside),
            Some(vec![0, 1, 2, 3, 4, 5, 6])
        );
        // most are missing: the steps beside a long one are long too
        let few_seen = at(&[0, 24, 48, 60, 72, 84, 108]);
        assert_eq!(
            places(&few_seen, Count::Alike),
            Some(vec![0, 2, 4, 5, 6, 7, 9])
        );
    }

    #[test]
    fn two_counts_that_no_symbol_has_are_tried_as_squares() {
        let sizes = |top, right| sizes(top, right).collect::<Vec<_>>();
        assert_eq!(sizes(18, 18), [(18, 18)]);
        assert_eq!(sizes(18, 16), [(18, 18), (16, 16)]);
        assert_eq!(sizes(26, 12), [(26, 12)]);
        assert_eq!(sizes(18, 8), [(18, 8)]);
    }
}
