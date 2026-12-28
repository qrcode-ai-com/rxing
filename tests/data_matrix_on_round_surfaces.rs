//! Data Matrix symbols on a bottle, turned aside: bent sides, and modules narrower to one end.
//!
//! Every picture is drawn here: a symbol on a cylinder seen from far away.
#![cfg(all(feature = "datamatrix", feature = "decoders", feature = "encoders"))]

use rxing::{
    BarcodeFormat, Binarizer, BinaryBitmap, EncodeHints, ImmutableReader, Luma8LuminanceSource,
    Point, RXingResult, Writer,
    common::{BitMatrix, DetectorRXingResult, HybridBinarizer},
    datamatrix::{
        DataMatrixReader, DataMatrixWriter, detector::zxing_cpp_detector::detect,
        encoder::SymbolShapeHint,
    },
};

/// Pixels of a module that faces us.
const MODULE: f32 = 6.0;

/// The way the bottle stands, a symbol along or across it.
#[derive(Clone, Copy, Debug)]
enum Axis {
    Upright,
    Lying,
}

/// A symbol on a bottle.
#[derive(Clone, Copy, Debug)]
struct Label {
    axis: Axis,
    /// The degrees of the bottle that the symbol goes around.
    span: f32,
    /// The degrees that its middle is turned aside.
    turn: f32,
    /// The degrees that the bottle leans towards us.
    lean: f32,
}

impl Label {
    /// Where the place `x`, `y` of a symbol of `width` by `height` modules is in the picture, from
    /// the middle of the bottle.
    fn seen(&self, (width, height): (f32, f32), (x, y): (f32, f32)) -> (f32, f32) {
        let (around, along, wide) = match self.axis {
            Axis::Upright => (x - width / 2.0, y - height / 2.0, width),
            Axis::Lying => (y - height / 2.0, x - width / 2.0, height),
        };
        let radius = wide / self.span.to_radians();
        let angle = self.turn.to_radians() + around / radius;
        let (sin, cos) = self.lean.to_radians().sin_cos();
        let (across, down) = (
            radius * angle.sin(),
            along * cos + radius * angle.cos() * sin,
        );
        match self.axis {
            Axis::Upright => (across * MODULE, down * MODULE),
            Axis::Lying => (down * MODULE, across * MODULE),
        }
    }

    /// A picture of the symbol, and where its four corners are, from the top left one on.
    fn drawn(&self, symbol: &BitMatrix) -> (Vec<u8>, u32, u32, [Point; 4]) {
        let size = (symbol.width() as f32, symbol.height() as f32);
        // two modules of light around
        let margin = [-2.0, size.0 + 2.0].map(|x| [-2.0, size.1 + 2.0].map(|y| (x, y)));
        let sides = (0..=32).flat_map(|i| {
            let part = i as f32 / 32.0;
            let [[top_left, _], [_, bottom_right]] = margin;
            let x = top_left.0 + (bottom_right.0 - top_left.0) * part;
            let y = top_left.1 + (bottom_right.1 - top_left.1) * part;
            [
                (x, top_left.1),
                (x, bottom_right.1),
                (top_left.0, y),
                (bottom_right.0, y),
            ]
        });
        let seen: Vec<_> = sides.map(|place| self.seen(size, place)).collect();
        let least = |of: fn(&(f32, f32)) -> f32| seen.iter().map(of).fold(f32::MAX, f32::min);
        let most = |of: fn(&(f32, f32)) -> f32| seen.iter().map(of).fold(f32::MIN, f32::max);
        let (left, top) = (least(|p| p.0).floor(), least(|p| p.1).floor());
        let width = (most(|p| p.0) - left).ceil() as u32;
        let height = (most(|p| p.1) - top).ceil() as u32;

        // each module as sixteen by sixteen points, each pixel dark when most points on it are
        const POINTS: u32 = 16;
        let mut dark = vec![0_i32; (width * height) as usize];
        let fine = |modules: u32| (0..modules * POINTS).map(|i| (i as f32 + 0.5) / POINTS as f32);
        for y in fine(symbol.height()) {
            for x in fine(symbol.width()) {
                let (across, down) = self.seen(size, (x, y));
                let (across, down) = ((across - left) as u32, (down - top) as u32);
                dark[(down * width + across) as usize] += if symbol.get(x as u32, y as u32) {
                    1
                } else {
                    -1
                };
            }
        }
        let picture = dark
            .iter()
            .map(|dark| if *dark > 0 { 20 } else { 240 })
            .collect();
        let corners = [(0.0, 0.0), (size.0, 0.0), size, (0.0, size.1)].map(|corner| {
            let (x, y) = self.seen(size, corner);
            Point::new(x - left, y - top)
        });
        (picture, width, height, corners)
    }

    fn read(&self, symbol: &BitMatrix) -> (Option<RXingResult>, [Point; 4]) {
        let (picture, width, height, corners) = self.drawn(symbol);
        let source = Luma8LuminanceSource::new(picture, width, height).unwrap();
        let mut image = BinaryBitmap::new(HybridBinarizer::new(source));
        (DataMatrixReader.immutable_decode(&mut image).ok(), corners)
    }
}

fn symbol(contents: &str, shape: SymbolShapeHint) -> BitMatrix {
    let hints = EncodeHints {
        DataMatrixShape: Some(shape),
        Margin: Some("0".to_owned()),
        ..Default::default()
    };
    DataMatrixWriter
        .encode_with_hints(contents, &BarcodeFormat::DATA_MATRIX, 0, 0, &hints)
        .unwrap()
}

/// Labels turned so far aside that a straight grid reads next to none of them.
fn labels() -> impl Iterator<Item = Label> {
    let turned = [
        (15.0, 60.0),
        (25.0, 50.0),
        (35.0, 40.0),
        (45.0, 30.0),
        (60.0, 30.0),
    ];
    [Axis::Upright, Axis::Lying]
        .into_iter()
        .flat_map(move |axis| {
            turned.into_iter().flat_map(move |(span, turn)| {
                [(turn, 0.0), (-turn, 0.0), (turn, 15.0), (-turn, 15.0)].map(|(turn, lean)| Label {
                    axis,
                    span,
                    turn,
                    lean,
                })
            })
        })
}

#[test]
fn a_symbol_turned_aside_on_a_bottle_is_read() {
    let mut leaning = [0; 2];
    let square = SymbolShapeHint::FORCE_SQUARE;
    for (contents, shape, size) in [
        ("950600", square, (10, 10)),
        ("95060001", square, (12, 12)),
        ("0195060001343521", square, (14, 14)),
        ("0109506000134352172709301000LOT20270412", square, (20, 20)),
        // four regions, each with its own border
        (
            "0109506000134352172709301000LOT20270412210000SN0001234567890ABCDEFGHIJKLMNOPQRST",
            square,
            (32, 32),
        ),
        (
            "0195060001343521172709301000",
            SymbolShapeHint::FORCE_RECTANGLE,
            (26, 12),
        ),
    ] {
        let symbol = symbol(contents, shape);
        assert_eq!((symbol.width(), symbol.height()), size, "{contents}");
        for label in labels() {
            let (read, corners) = label.read(&symbol);
            if label.lean != 0.0 {
                leaning[usize::from(read.is_some())] += 1;
            }
            let Some(read) = read else {
                assert_ne!(label.lean, 0.0, "{contents}, {label:?}: nothing");
                continue;
            };
            assert_eq!(read.getText(), contents, "{label:?}");
            for (found, drawn) in read.getPoints().iter().zip(corners) {
                assert!(
                    found.distance(drawn) < MODULE,
                    "{contents}, {label:?}: a corner at {found}, not {drawn}"
                );
            }
        }
    }
    // three out of four of those that lean towards us
    let [unread, read] = leaning;
    assert!(read > 3 * unread, "{unread} left, {read} read");
}

/// A flat symbol is read by the straight grid, and its places are those of that grid.
#[test]
fn a_flat_symbol_is_read_by_its_straight_grid() {
    let symbol = symbol(
        "0109506000134352172709301000LOT20270412",
        SymbolShapeHint::FORCE_SQUARE,
    );
    let flat = Label {
        axis: Axis::Upright,
        span: 0.5,
        turn: 0.0,
        lean: 0.0,
    };
    let (picture, width, height, _) = flat.drawn(&symbol);
    let source = Luma8LuminanceSource::new(picture, width, height).unwrap();
    let binarizer = HybridBinarizer::new(source);
    let straight = detect(binarizer.get_black_matrix().unwrap(), false, true).unwrap();
    let read = flat.read(&symbol).0.unwrap();
    assert_eq!(read.getPoints(), straight[0].getPoints());
}

/// The next number of a series that is the same each time.
fn next(state: &mut u64) -> u64 {
    // the constants of splitmix64
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut mixed = *state;
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    mixed ^ (mixed >> 31)
}

/// Modules turned over inside the symbol, more and more of them: its text, or nothing.
#[test]
fn a_damaged_symbol_gives_its_text_or_nothing() {
    let mut state = 1;
    for contents in ["950600", "95060001", "0195060001343521"] {
        let whole = symbol(contents, SymbolShapeHint::FORCE_SQUARE);
        let inner = u64::from(whole.width() - 2);
        let mut read = [0; 2];
        for label in labels() {
            for damage in 1..=12 {
                let mut damaged = whole.clone();
                for _ in 0..damage {
                    let [x, y] = [0; 2].map(|_| 1 + (next(&mut state) % inner) as u32);
                    damaged.flip_coords(x, y);
                }
                let text = label.read(&damaged).0.map(|read| read.getText().to_owned());
                assert!(
                    text.as_deref().is_none_or(|text| text == contents),
                    "{contents}, {label:?}, {damage} modules turned over: {text:?}"
                );
                read[usize::from(text.is_some())] += 1;
            }
        }
        assert!(read.iter().all(|count| *count > 0), "{contents}: {read:?}");
    }
}
