//! Where the guards of an EAN-13, an EAN-8, a UPC-A and a UPC-E are looked for: after the digit they
//! follow, not further along the row.
//!
//! A row that leaves a turned symbol by a corner crosses a part of a guard only. The rows here are
//! made of modules, or drawn as a sheet of turned labels, with the place of every bar known.
#![cfg(all(feature = "decoders", feature = "encoders", feature = "oned"))]

use rxing::{
    BarcodeFormat, Binarizer, DecodeHints, Luma8LuminanceSource, RXingResult,
    RXingResultMetadataType, RXingResultMetadataValue,
    common::{BitArray, GlobalHistogramBinarizer},
    oned::{
        EAN8Reader, EAN8Writer, EAN13Reader, EAN13Writer, ITFWriter, MultiFormatUPCEANReader,
        OneDReader, OneDimensionalCodeWriter, UPCAReader, UPCEReader, UPCEWriter,
    },
};

// Two numbers of each kind. A reader asks for light after the last guard, as wide as the guard. The
// last digit of the EANs and of the UPC-As, 6, ends on a space of four modules: upside down, those
// symbols start with a guard and such a light, which a search further along the row could take.
const EAN_13: (BarcodeFormat, &str) = (BarcodeFormat::EAN_13, "9506006246806");
const EAN_8: (BarcodeFormat, &str) = (BarcodeFormat::EAN_8, "95061016");
const UPC_A: (BarcodeFormat, &str) = (BarcodeFormat::UPC_A, "950600246806");
const UPC_E: (BarcodeFormat, &str) = (BarcodeFormat::UPC_E, "09506000");
const NEXT: [(BarcodeFormat, &str); 4] = [
    (BarcodeFormat::EAN_13, "9506006456786"),
    (BarcodeFormat::EAN_8, "95060026"),
    (BarcodeFormat::UPC_A, "950600456786"),
    (BarcodeFormat::UPC_E, "09506019"),
];

/// The modules of the last guard.
fn last_guard(format: BarcodeFormat) -> usize {
    if format == BarcodeFormat::UPC_E { 6 } else { 3 }
}

fn modules(format: BarcodeFormat, number: &str) -> Vec<bool> {
    match format {
        BarcodeFormat::EAN_13 => EAN13Writer.encode_oned(number),
        BarcodeFormat::UPC_A => EAN13Writer.encode_oned(&format!("0{number}")),
        BarcodeFormat::EAN_8 => EAN8Writer.encode_oned(number),
        BarcodeFormat::UPC_E => UPCEWriter.encode_oned(number),
        _ => panic!("no writer here for {format:?}"),
    }
    .unwrap()
}

/// A row drawn from left to right.
#[derive(Default)]
struct Row(Vec<bool>);

impl Row {
    fn light(self, pixels: usize) -> Self {
        self.pixels(false, pixels)
    }

    fn pixels(mut self, dark: bool, pixels: usize) -> Self {
        self.0.extend(std::iter::repeat_n(dark, pixels));
        self
    }

    fn modules(mut self, modules: &[bool], pixels: usize) -> Self {
        for &dark in modules {
            self = self.pixels(dark, pixels);
        }
        self
    }

    fn read(&self, format: BarcodeFormat) -> Option<RXingResult> {
        let mut row = BitArray::with_size(self.0.len());
        for (x, _) in self.0.iter().enumerate().filter(|(_, dark)| **dark) {
            row.set(x);
        }
        let hints = DecodeHints::default();
        match format {
            BarcodeFormat::EAN_13 => EAN13Reader.decode_row(0, &row, &hints),
            BarcodeFormat::UPC_A => UPCAReader::default().decode_row(0, &row, &hints),
            BarcodeFormat::EAN_8 => EAN8Reader.decode_row(0, &row, &hints),
            BarcodeFormat::UPC_E => UPCEReader.decode_row(0, &row, &hints),
            _ => panic!("no reader here for {format:?}"),
        }
        .ok()
    }

    /// The number read, with the middles of its first and last guards.
    fn number(&self, format: BarcodeFormat) -> Option<(String, f32, f32)> {
        let read = self.read(format)?;
        let points = read.getPoints();
        Some((read.getText().to_owned(), points[0].x, points[1].x))
    }
}

/// What a symbol of `length` modules drawn after `before` pixels of light says of its place.
fn place(
    (format, number): (BarcodeFormat, &str),
    before: usize,
    length: usize,
    pixels: usize,
) -> Option<(String, f32, f32)> {
    let half = |modules: usize| (modules * pixels) as f32 / 2.0;
    Some((
        number.to_owned(),
        before as f32 + half(3),
        (before + length * pixels) as f32 - half(last_guard(format)),
    ))
}

#[test]
fn a_symbol_cut_in_its_last_guard_takes_none_from_the_next_symbol() {
    // the next symbol, one way up and the other
    let next: Vec<(&str, Vec<bool>)> = NEXT
        .into_iter()
        .flat_map(|(format, number)| {
            let upright = modules(format, number);
            let upside_down = upright.iter().rev().copied().collect();
            [(number, upright), (number, upside_down)]
        })
        .collect();
    for (format, number) in [EAN_13, EAN_8, UPC_A, UPC_E] {
        let whole = modules(format, number);
        let guard = last_guard(format);
        for left in 0..=guard {
            let expected = if left == guard {
                place((format, number), 48, whole.len(), 4)
            } else {
                None
            };
            for (other, other_modules) in &next {
                for pixels in [3, 4, 6] {
                    let row = Row::default()
                        .light(48)
                        .modules(&whole[..whole.len() - guard + left], 4)
                        .light(80)
                        .modules(other_modules, pixels)
                        .light(80);
                    assert_eq!(
                        row.number(format),
                        expected,
                        "{number}, {left} modules of its last guard, then {other}"
                    );
                }
            }
        }
    }
}

/// Two symbols that start with the same digits: the left half of the first and the right half of the
/// second make the number of the second, from a place where neither lies.
#[test]
fn a_symbol_cut_in_its_middle_guard_takes_no_half_of_the_next_symbol() {
    for ((format, number), (_, next), half) in [(EAN_13, NEXT[0], 6), (EAN_8, NEXT[1], 4)] {
        let (first, second) = (modules(format, number), modules(format, next));
        for left in 1..5 {
            let row = Row::default()
                .light(48)
                .modules(&first[..3 + half * 7 + left], 4)
                .light(80)
                // from the last digit before its middle guard
                .modules(&second[3 + (half - 1) * 7..], 4)
                .light(80);
            assert_eq!(
                row.number(format),
                None,
                "{number}, {left} modules of its middle guard, then {next}"
            );
        }
    }
}

#[test]
fn a_last_guard_has_the_modules_of_the_digits() {
    for (format, number) in [EAN_13, EAN_8, UPC_A, UPC_E] {
        let whole = modules(format, number);
        let digits = whole.len() - last_guard(format);
        let row = |pixels: usize| {
            Row::default()
                .light(120)
                .modules(&whole[..digits], 10)
                .modules(&whole[digits..], pixels)
                .light(200)
                .number(format)
                .map(|(number, _, _)| number)
        };
        let read = Some(number.to_owned());
        assert_eq!(row(10), read);
        assert_eq!(row(14), read, "wide by four tenths of a module");
        assert_eq!(row(6), read, "narrow by four tenths of a module");
        assert_eq!(row(15), None, "wide by half a module");
        assert_eq!(row(5), None, "narrow by half a module");
        assert_eq!(row(20), None, "twice as wide");
    }
}

/// Ink that spreads takes from the spaces what it gives to the bars: the guards are as wide as
/// before, and each of their bars and spaces is off by four tenths of a module.
#[test]
fn guards_whose_ink_has_spread_are_read() {
    for (format, number) in [EAN_13, EAN_8, UPC_A, UPC_E] {
        let whole = modules(format, number);
        let mut row = Row::default().light(120).modules(&whole, 10).light(120);
        let printed = row.0.clone();
        for x in 0..printed.len() - 4 {
            if printed[x] && !printed[x + 1] {
                row.0[x + 1..=x + 4].fill(true);
            }
        }
        let (read, left, right) = row.number(format).expect("a symbol printed fat");
        assert_eq!(read, number);
        let (_, first, last) = place((format, number), 120, whole.len(), 10).unwrap();
        assert!((left - first).abs() <= 4.0, "{number}: {left}, not {first}");
        assert!((right - last).abs() <= 4.0, "{number}: {right}, not {last}");
    }
}

/// A speck at the head of a guard is stepped over, no further than seven tenths of a module.
#[test]
fn a_speck_before_a_guard_is_stepped_over() {
    for (format, number) in [EAN_13, EAN_8, UPC_A, UPC_E] {
        let whole = modules(format, number);
        let end = whole.len() - last_guard(format);
        let middle = match format {
            BarcodeFormat::EAN_13 | BarcodeFormat::UPC_A => Some(3 + 6 * 7),
            BarcodeFormat::EAN_8 => Some(3 + 4 * 7),
            _ => None,
        };
        for guard in middle.into_iter().chain([end]) {
            // of the colour the guard starts with, and the other one up to the guard
            let first = whole[guard];
            let row = |wide: usize| {
                Row::default()
                    .light(120)
                    .modules(&whole[..guard], 10)
                    .pixels(first, 1)
                    .pixels(!first, wide - 1)
                    .modules(&whole[guard..], 10)
                    .light(120)
                    .number(format)
            };
            let (_, left, right) = place((format, number), 120, whole.len(), 10).unwrap();
            assert_eq!(
                row(7),
                Some((number.to_owned(), left, right + 7.0)),
                "{number}, module {guard}"
            );
            assert_eq!(row(8), None, "{number}, module {guard}");
        }
    }
}

/// The last guard of an EAN or a UPC-A in runs of pixels, a bar first, after digits of ten pixels a
/// module: the number read, with the middles of its first and last guards.
///
/// The bars of the digits have taken `spread` pixels of each space after them, as blur does.
fn with_last_guard(
    (format, number): (BarcodeFormat, &str),
    spread: usize,
    runs: &[usize],
) -> Option<(String, f32, f32)> {
    let whole = modules(format, number);
    let digits = whole.len() - last_guard(format);
    let mut row = Row::default().light(120).modules(&whole[..digits], 10);
    for bar in (4..=digits).filter(|&end| whole[end - 1] && !whole[end]) {
        row.0[120 + bar * 10..][..spread].fill(true);
    }
    for (i, &pixels) in runs.iter().enumerate() {
        row = row.pixels(i % 2 == 0, pixels);
    }
    row.number(format)
}

/// The place of the symbol of [`with_last_guard`] when its last guard is `wide` pixels wide.
fn with_guard_of(
    (format, number): (BarcodeFormat, &str),
    wide: usize,
) -> Option<(String, f32, f32)> {
    let digits = modules(format, number).len() - last_guard(format);
    let right = (120 + digits * 10) as f32 + wide as f32 / 2.0;
    Some((number.to_owned(), 135.0, right))
}

/// Blur closes a last guard sooner than the bars of a digit: light lies on one side of it. Its two
/// bars and its space are one bar then, about three modules wide, and lie where the last digit ends.
#[test]
fn a_last_guard_closed_by_blur_is_read_at_its_place() {
    for symbol in [EAN_13, EAN_8, UPC_A] {
        for wide in [24, 30, 36, 44] {
            let expected = with_guard_of(symbol, wide);
            assert_eq!(with_last_guard(symbol, 2, &[wide, 120]), expected);
            // three specks further along look like a guard, and are none
            let specks = [wide, 60, 3, 3, 3, 120];
            assert_eq!(with_last_guard(symbol, 2, &specks), expected, "{wide}");
        }
        for (runs, what) in [
            ([22, 120], "a bar two modules wide"),
            ([45, 120], "a bar four modules and a half wide"),
            ([30, 49], "no more light after it than a digit holds"),
        ] {
            let row = [&runs[..], &[10, 120]].concat();
            assert_eq!(
                with_last_guard(symbol, 2, &row),
                None,
                "{}, {what}",
                symbol.1
            );
        }
        let light = [30, 50, 10, 120];
        assert_eq!(
            with_last_guard(symbol, 2, &light),
            with_guard_of(symbol, 30)
        );
    }
}

/// Nothing closes the last guard of a sharp print: a wide bar there is a wide bar.
#[test]
fn a_wide_bar_after_sharp_digits_is_no_last_guard() {
    for symbol in [EAN_13, EAN_8, UPC_A] {
        assert_eq!(with_last_guard(symbol, 0, &[30, 120]), None);
        assert_eq!(
            with_last_guard(symbol, 1, &[30, 120]),
            with_guard_of(symbol, 30)
        );
        // a space all but closed shows the blur by itself
        let thin = [13, 3, 16, 120];
        assert_eq!(with_last_guard(symbol, 0, &thin), with_guard_of(symbol, 32));
    }
}

/// The bars and spaces of an ITF are thin or wide. A row that crosses one can start like an EAN-13,
/// go through as many digits, and come to a wide bar where the last guard would be. Each of these
/// four gave the number beside it, on a sharp print, when such a bar was enough.
#[test]
fn an_itf_gives_no_ean_13() {
    for (content, other, thin, wide) in [
        ("29502180659344", "9662674160506", 5, 14),
        ("19501119366349", "9362675135236", 5, 14),
        ("19502122796369", "9362674004649", 4, 11),
        ("39503199066311", "4769671300616", 4, 11),
    ] {
        let modules = ITFWriter.encode_oned(content).unwrap();
        let mut row = Row::default().light(60);
        for run in modules.chunk_by(|a, b| a == b) {
            row = row.pixels(run[0], if run.len() == 1 { thin } else { wide });
        }
        let read = row.light(60).number(BarcodeFormat::EAN_13);
        assert_eq!(read, None, "{content} gives {other}");
    }
}

/// One bar says less than a guard does. It is taken for one where a digit is measured well enough to
/// say where the guard ends, not where a module is little more than a pixel wide.
#[test]
fn a_last_guard_of_one_bar_needs_modules_of_more_than_a_pixel() {
    // a module of so many tenths of a pixel: some are a pixel wide, the others two
    let read = |(format, number): (BarcodeFormat, &str), tenths: usize, guard: [bool; 3]| {
        let whole = modules(format, number);
        let digits = &whole[..whole.len() - last_guard(format)];
        let rows = (0..10).map(|start| {
            let edge = |module: usize| (module * tenths + start) / 10;
            let mut row = Row::default().light(40);
            for (k, &dark) in digits.iter().chain(&guard).enumerate() {
                row = row.pixels(dark, edge(k + 1) - edge(k));
            }
            row.light(40).number(format)
        });
        let read: Vec<_> = rows.flatten().map(|(number, ..)| number).collect();
        assert!(read.iter().all(|read| read == number), "{read:?}");
        read.len()
    };
    for symbol in [EAN_13, EAN_8, UPC_A] {
        for (tenths, closed) in [(13, false), (14, false), (16, true), (17, true)] {
            let guard = read(symbol, tenths, [true, false, true]);
            assert!(guard > 0, "{}, {tenths}", symbol.1);
            let bar = read(symbol, tenths, [true; 3]);
            assert_eq!(bar > 0, closed, "{}, {tenths}: {bar}", symbol.1);
        }
    }
}

/// The space of a last guard that blur has all but closed: three tenths of a module wide.
#[test]
fn a_last_guard_with_a_thin_space_is_read_at_its_place() {
    for symbol in [EAN_13, EAN_8, UPC_A] {
        for runs in [[13, 3, 16, 120], [16, 3, 18, 120]] {
            assert_eq!(
                with_last_guard(symbol, 0, &runs),
                with_guard_of(symbol, runs[..3].iter().sum()),
                "{} {runs:?}",
                symbol.1
            );
        }
    }
}

/// A speck in a bar or in a space of a guard cuts it in two. The guard still ends where so many
/// modules after its digit end.
#[test]
fn a_guard_cut_by_a_speck_is_read_at_its_place() {
    for (format, number) in [EAN_13, EAN_8, UPC_A] {
        let whole = modules(format, number);
        let last = whole.len() - last_guard(format);
        let middle = 3 + 7 * if format == BarcodeFormat::EAN_8 { 4 } else { 6 };
        // not the last two modules of the middle guard: the runs up to the speck pass for its pattern
        for cut in (middle..middle + 3).chain(last..whole.len()) {
            let mut row = Row::default().light(120).modules(&whole, 10).light(120);
            let x = 120 + cut * 10;
            row.0[x + 4..x + 7].fill(!whole[cut]);
            assert_eq!(
                row.number(format),
                place((format, number), 120, whole.len(), 10),
                "{number}, a speck in module {cut}"
            );
        }
    }
}

/// The modules of an add-on of two or five digits.
fn add_on(digits: &str) -> Vec<bool> {
    const ODD: [&str; 10] = [
        "0001101", "0011001", "0010011", "0111101", "0100011", "0110001", "0101111", "0111011",
        "0110111", "0001011",
    ];
    let parity = match digits {
        "12" => "OO",
        "52495" => "EOEOO",
        _ => panic!("no parity here for {digits}"),
    };
    let mut modules = String::from("1011");
    for (i, (digit, set)) in digits.chars().zip(parity.chars()).enumerate() {
        if i > 0 {
            modules += "01";
        }
        let odd = ODD[digit.to_digit(10).unwrap() as usize];
        if set == 'O' {
            modules += odd;
        } else {
            let flip = |bit| if bit == '1' { '0' } else { '1' };
            modules.extend(odd.chars().rev().map(flip));
        }
    }
    modules.chars().map(|bit| bit == '1').collect()
}

fn add_on_of(read: &RXingResult) -> Option<&str> {
    match read
        .getRXingResultMetadata()
        .get(&RXingResultMetadataType::UPC_EAN_EXTENSION)
    {
        Some(RXingResultMetadataValue::UpcEanExtension(digits)) => Some(digits),
        _ => None,
    }
}

#[test]
fn an_add_on_is_read_after_its_symbol_and_nowhere_else() {
    for (format, number) in [EAN_13, EAN_8, UPC_A, UPC_E] {
        let whole = modules(format, number);
        for digits in ["12", "52495"] {
            let add_on = add_on(digits);
            let row = |symbol: &[bool]| {
                Row::default()
                    .light(48)
                    .modules(symbol, 4)
                    .light(36)
                    .modules(&add_on, 4)
                    .light(48)
                    .read(format)
            };
            let read = row(&whole).expect("a symbol and its add-on");
            assert_eq!((read.getText(), add_on_of(&read)), (number, Some(digits)));
            let points: Vec<f32> = read.getPoints().iter().map(|point| point.x).collect();
            let (_, left, right) = place((format, number), 48, whole.len(), 4).unwrap();
            let start = (48 + whole.len() * 4 + 36) as f32;
            assert_eq!(points[..3], [left, right, start + 8.0], "{number} {digits}");

            // a symbol cut in its last guard borrows none from its add-on
            let cut = row(&whole[..whole.len() - 2]);
            assert_eq!(cut.map(|read| read.getText().to_owned()), None);
        }
        // nor does a whole one take the next symbol for an add-on
        let row = Row::default()
            .light(48)
            .modules(&whole, 4)
            .light(80)
            .modules(&modules(EAN_13.0, "9506006456786"), 4)
            .light(80);
        let read = row.read(format).expect("a whole symbol");
        assert_eq!((read.getText(), add_on_of(&read)), (number, None));
    }
}

/// A label of a sheet, turned about its middle.
struct Label {
    number: &'static str,
    modules: Vec<bool>,
    middle: (f32, f32),
    /// Pixels down per pixel to the right.
    turn: f32,
    upside_down: bool,
    pixels: f32,
    /// Modules.
    height: f32,
}

impl Label {
    /// Where `(x, y)` lies: modules from the first bar along the label, and across it from its
    /// middle.
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let module = self.turn.hypot(1.0) * self.pixels * if self.upside_down { -1.0 } else { 1.0 };
        let (x, y) = (x - self.middle.0, y - self.middle.1);
        (
            (x + self.turn * y) / module + self.modules.len() as f32 / 2.0,
            (y - self.turn * x) / module,
        )
    }

    fn is_dark(&self, x: f32, y: f32) -> bool {
        let (along, across) = self.at(x, y);
        across.abs() <= self.height / 2.0
            && along >= 0.0
            && self.modules.get(along as usize).is_some_and(|dark| *dark)
    }
}

/// A sheet of two turned labels, the second one upside down, each low enough for some rows to leave it
/// by a corner. Every row is read, and every row backward: the numbers read lie on the bars of their
/// own labels, and both are read.
#[test]
fn each_number_of_a_sheet_of_turned_labels_lies_on_its_own_bars() {
    const WIDTH: usize = 900;
    const HEIGHT: usize = 300;
    for ((format, first), (_, second)) in [EAN_13, EAN_8, UPC_A, UPC_E].into_iter().zip(NEXT) {
        let numbers = [first, second];
        for turn in [0.12, 0.2, 0.3] {
            let label = |number, x, turn: f32, upside_down| {
                let modules = modules(format, number);
                Label {
                    number,
                    middle: (x, 150.0),
                    turn,
                    upside_down,
                    pixels: 3.4,
                    height: 1.2 * modules.len() as f32 * turn.abs(),
                    modules,
                }
            };
            let labels = [
                label(first, 220.0, turn, false),
                label(second, 680.0, -turn, true),
            ];
            // each pixel is the mean of nine points of it
            let sheet = (0..WIDTH * HEIGHT)
                .map(|i| {
                    let dark = (0..9).filter(|point| {
                        let x = (i % WIDTH) as f32 + (point % 3) as f32 / 3.0 + 1.0 / 6.0;
                        let y = (i / WIDTH) as f32 + (point / 3) as f32 / 3.0 + 1.0 / 6.0;
                        labels.iter().any(|label| label.is_dark(x, y))
                    });
                    255 - 28 * dark.count() as u8
                })
                .collect();

            let source = Luma8LuminanceSource::new(sheet, WIDTH as u32, HEIGHT as u32).unwrap();
            let binarizer = GlobalHistogramBinarizer::new(source);
            let hints = DecodeHints::default();
            let mut reader = MultiFormatUPCEANReader::new(&hints);
            let mut rows = [0; 2];
            for y in 0..HEIGHT {
                let Ok(row) = binarizer.get_black_row(y) else {
                    continue;
                };
                let mut row = row.into_owned();
                for backward in [false, true] {
                    if backward {
                        row.reverse();
                    }
                    let Ok(read) = reader.decode_row(y as u32, &row, &hints) else {
                        continue;
                    };
                    // the left half of an EAN-13 has the bars of a UPC-E: another matter
                    let Some(i) = labels.iter().position(|l| l.number == read.getText()) else {
                        continue;
                    };
                    rows[i] += 1;
                    for point in read.getPoints() {
                        let x = if backward {
                            WIDTH as f32 - point.x
                        } else {
                            point.x
                        };
                        let (along, across) = labels[i].at(x, y as f32 + 0.5);
                        assert!(
                            (-1.5..=labels[i].modules.len() as f32 + 1.5).contains(&along)
                                && across.abs() <= labels[i].height / 2.0 + 1.5,
                            "{} turned {turn}, row {y}: a point {along} modules along, {across} across",
                            labels[i].number
                        );
                    }
                }
            }
            assert!(
                rows.iter().all(|rows| *rows > 0),
                "{numbers:?} turned {turn}: {rows:?} rows"
            );
        }
    }
}
