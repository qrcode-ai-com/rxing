// SPDX-License-Identifier: Apache-2.0

use crate::{
    BinaryBitmap, Luma8LuminanceSource, RXingResult, RXingResultMetadataType,
    RXingResultMetadataValue, Reader,
    common::{BitMatrix, HybridBinarizer},
    qrcode::cpp_port::{
        QrReader,
        decoder::{Decode, M1DataIsWhole},
    },
};

/// Draws the symbol with 4 pixels per module and a 4-module quiet zone, and reads it
/// with QrReader and default hints, as MultiFormatReader does.
fn decode(code_str: &str) -> RXingResult {
    const SCALE: u32 = 4;
    const QUIET: u32 = 4;
    let matrix = BitMatrix::parse_strings(code_str, "X", " ").unwrap();
    let width = (matrix.getWidth() + 2 * QUIET) * SCALE;
    let height = (matrix.getHeight() + 2 * QUIET) * SCALE;
    let mut pixels = vec![255; (width * height) as usize];
    for y in 0..height {
        for x in 0..width {
            let (mx, my) = (x / SCALE, y / SCALE);
            if (QUIET..QUIET + matrix.getWidth()).contains(&mx)
                && (QUIET..QUIET + matrix.getHeight()).contains(&my)
                && matrix.get(mx - QUIET, my - QUIET)
            {
                pixels[(y * width + x) as usize] = 0;
            }
        }
    }
    let source = Luma8LuminanceSource::new(pixels, width, height).unwrap();
    QrReader
        .decode(&mut BinaryBitmap::new(HybridBinarizer::new(source)))
        .unwrap()
}

#[test]
fn StructuredAppendMetadata() {
    // zint -b QRCODE --structapp=2,3,77 -d ABC: symbol 2 of 3, parity data 77
    const CODE_STR: &str = r"XXXXXXX X XXX XXXXXXX
X     X XXX X X     X
X XXX X XX    X XXX X
X XXX X  X  X X XXX X
X XXX X  X XX X XXX X
X     X XXX   X     X
XXXXXXX X X X XXXXXXX
        X  X         
  XXX X XXXXXXXX  XXX
 XXXXX XX X  X    X X
     XXXX  X  XX  X  
X  X    XX XX X   XX 
X XX XXXX  X   X XXXX
        X XXX  X     
XXXXXXX  XXX  X XXXX 
X     X  X XX  XXX  X
X XXX X X  X X  X X  
X XXX X XXX   XX X X 
X XXX X XXX XX X XX  
X     X  X X X X  XXX
XXXXXXX  XX X  X X   
";
    let result = decode(CODE_STR);
    assert_eq!(result.getText(), "ABC");

    let metadata = result.getRXingResultMetadata();
    // Symbol sequence indicator: position - 1 = 1, then total - 1 = 2 (ISO/IEC 18004:2015 8.2)
    assert_eq!(
        metadata.get(&RXingResultMetadataType::STRUCTURED_APPEND_SEQUENCE),
        Some(&RXingResultMetadataValue::StructuredAppendSequence(
            (1 << 4) | 2
        ))
    );
    assert_eq!(
        metadata.get(&RXingResultMetadataType::STRUCTURED_APPEND_PARITY),
        Some(&RXingResultMetadataValue::StructuredAppendParity(77))
    );
}

#[test]
fn NoStructuredAppendMetadata() {
    // zint -b QRCODE -d ABC
    const QR_STR: &str = r"XXXXXXX X X X XXXXXXX
X     X X  X  X     X
X XXX X  XX X X XXX X
X XXX X X     X XXX X
X XXX X X XXX X XXX X
X     X XXXXX X     X
XXXXXXX X X X XXXXXXX
           X         
   X  X  XXX   XXX XX
XXX XX X   X XX  X   
 XX  XX     X X  X   
 XX    X XXXX      XX
  X X XXXX X    X XX 
        X    XXXXX X 
XXXXXXX  X X   X XX X
X     X     X  XXX   
X XXX X   X X  XX XXX
X XXX X X   XX   XXXX
X XXX X  X  XX  X   X
X     X  X    X X X X
XXXXXXX  X XXXX XXX  
";
    // zint -b MICROQR -d 12345 (Micro QR has no Structured Append, ISO/IEC 18004:2015 8.1)
    const MQR_STR: &str = r"XXXXXXX X X
X     X XX 
X XXX X X  
X XXX X    
X XXX X XXX
X     X  XX
XXXXXXX X  
         XX
XX  XXX  XX
 X X   XX  
XXXX     XX
";
    for (code_str, text) in [(QR_STR, "ABC"), (MQR_STR, "12345")] {
        let result = decode(code_str);
        assert_eq!(result.getText(), text);

        let metadata = result.getRXingResultMetadata();
        assert_eq!(
            metadata.get(&RXingResultMetadataType::STRUCTURED_APPEND_SEQUENCE),
            None
        );
        assert_eq!(
            metadata.get(&RXingResultMetadataType::STRUCTURED_APPEND_PARITY),
            None
        );
    }
}

// zint -b MICROQR -d 12345
const M1_12345: &str = r"XXXXXXX X X
X     X XX 
X XXX X X  
X XXX X    
X XXX X XXX
X     X  XX
XXXXXXX X  
         XX
XX  XXX  XX
 X X   XX  
XXXX     XX
";

fn read(symbol: &BitMatrix, wrong: &[(u32, u32)]) -> Option<String> {
    let mut symbol = symbol.clone();
    for &(x, y) in wrong {
        symbol.flip_coords(x, y);
    }
    Decode(&symbol).ok().map(|read| read.text())
}

/// The modules of an M1 that hold codewords: 36 of them, all but the first row and column and
/// the corner with the finder pattern and the format.
fn m1_codewords() -> impl Iterator<Item = (u32, u32)> {
    (1..11)
        .flat_map(|y| (1..11).map(move |x| (x, y)))
        .filter(|&(x, y)| x > 8 || y > 8)
}

/// The last data codeword of a version M1 or M3 has four modules, and they are its high half.
/// Read as its low half, a whole symbol had one codeword wrong before any module was.
#[test]
fn TheHalfCodewordIsAHighHalf() {
    let m1 = BitMatrix::parse_strings(M1_12345, "X", " ").unwrap();
    assert_eq!(read(&m1, &[]).as_deref(), Some("12345"));
    assert_eq!(m1_codewords().count(), 36);
    for wrong in m1_codewords() {
        assert_eq!(read(&m1, &[wrong]).as_deref(), Some("12345"), "{wrong:?}");
    }

    // segno, version M3-L: three codewords wrong are as many as its six check codewords correct
    let m3 = BitMatrix::parse_strings(
        r"XXXXXXX X X X X
X     X  XX XX 
X XXX X   XXXXX
X XXX X  X  XX 
X XXX X XX X X 
X     X X X XXX
XXXXXXX XXXXXX 
        X    X 
XXXX XX     X  
 XXXX XX X  XXX
XX XXXXX   XXXX
  XXXX XX   X X
XX    X X XX   
 X  XX   X XX X
X  XXX X   XXXX
",
        "X",
        " ",
    )
    .unwrap();
    let text = Some("12345678901234567890123");
    assert_eq!(read(&m3, &[]).as_deref(), text);
    let wrong = [(14, 14), (14, 10), (14, 6), (14, 2)];
    assert_eq!(read(&m3, &wrong[..3]).as_deref(), text);
    assert_eq!(read(&m3, &wrong), None);
}

/// An M1 with an error in its data is read when the rest of it is that of an M1.
#[test]
fn ACorrectedM1HasItsPatterns() {
    let m1 = BitMatrix::parse_strings(M1_12345, "X", " ").unwrap();
    let text = Some("12345");
    let data = (10, 10);
    // the timing pattern of a side, and the finder pattern with its separator
    let (timing, finder) = ([(9, 0), (0, 10)], [(3, 3), (1, 5), (7, 2), (4, 7)]);
    for patterns in [&timing[..], &finder[..]] {
        // nothing is asked of a symbol without an error
        assert_eq!(read(&m1, patterns).as_deref(), text);
        let (_, fewer) = patterns.split_first().unwrap();
        assert_eq!(read(&m1, &[fewer, &[data]].concat()).as_deref(), text);
        assert_eq!(read(&m1, &[patterns, &[data]].concat()), None);
    }
    // two modules of the format can be wrong, not three
    let format = [(1, 8), (2, 8), (3, 8)];
    assert_eq!(read(&m1, &format).as_deref(), text);
    assert_eq!(read(&m1, &[format[0], format[1], data]).as_deref(), text);
    assert_eq!(read(&m1, &[&format[..], &[data]].concat()), None);
}

#[test]
fn TheDataOfAnM1IsDigitsThenZeros() {
    // 101 0001111011 0101101 is 5 digits, 123 and 45
    assert!(M1DataIsWhole(&[0xA3, 0xDA, 0xD0]));
    assert!(!M1DataIsWhole(&[0xA3, 0xDA, 0xD1]));
    // 100 0001111011 0100 000 is 4 digits, and 001 0111 one
    assert!(M1DataIsWhole(&[0x83, 0xDA, 0x00]));
    assert!(!M1DataIsWhole(&[0x83, 0xDA, 0x10]));
    assert!(M1DataIsWhole(&[0x2E, 0x00, 0x00]));
    assert!(!M1DataIsWhole(&[0x2F, 0x00, 0x00]));
    assert!(!M1DataIsWhole(&[0x2E, 0x01, 0x00]));
    // no digit, and more of them than there is room for
    assert!(!M1DataIsWhole(&[0x00, 0x00, 0x00]));
    assert!(!M1DataIsWhole(&[0xC0, 0x00, 0x00]));
    assert!(!M1DataIsWhole(&[0x2E, 0x00]));
}
