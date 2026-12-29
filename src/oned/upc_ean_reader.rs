/*
 * Copyright 2008 ZXing authors
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

use crate::{
    BarcodeFormat, Binarizer, Exceptions, RXingResult, RXingResultMetadataType,
    RXingResultMetadataValue, Reader,
    common::{BitArray, Result},
    oned::{
        oned_constants::upc_ean_shared::{MIDDLE_PATTERN, START_END_PATTERN},
        upcean_common::checkStandardUPCEANChecksum,
    },
    point,
};

use super::{EANManufacturerOrgSupport, OneDReader, UPCEANExtensionSupport, one_d_reader};

use once_cell::sync::Lazy;

pub static EAN_MANUFACTURER_SUPPORT: Lazy<EANManufacturerOrgSupport> =
    Lazy::new(EANManufacturerOrgSupport::default);
pub static UPC_EAN_EXTENSION_SUPPORT: Lazy<UPCEANExtensionSupport> =
    Lazy::new(UPCEANExtensionSupport::default);

// These two values are critical for determining how permissive the decoding will be.
// We've arrived at these values through a lot of trial and error. Setting them any higher
// lets false positives creep in quickly.
pub const MAX_AVG_VARIANCE: f32 = 0.48;
pub const MAX_INDIVIDUAL_VARIANCE: f32 = 0.7;

/// Modules of a digit.
const DIGIT_MODULES: f32 = 7.0;

/// The guard that follows the digit ending at `digitEnd`, the pixel past the four runs that
/// [`UPCEANReader::decodeDigit`] read: the middle guard of an EAN-13 or an EAN-8, the end guard of
/// either, the end pattern of a UPC-E.
///
/// [`UPCEANReader::findGuardPattern`] steps over the runs that are no guard, up to the end of the
/// row. A row that leaves a turned symbol by a corner crosses a part of a guard only, and the
/// search then ends on the bars of whatever comes next, another symbol for one. So the guard found
/// is held to the digit before it:
///
/// - it starts where the digit ends, but for a speck the search stepped over, no wider than one bar
///   or space of a digit may be off by, [`MAX_INDIVIDUAL_VARIANCE`] of a module;
/// - it is as wide as so many modules of that digit, give or take what a digit may be off by on the
///   whole, [`MAX_AVG_VARIANCE`]. The guard is measured whole: ink that spreads takes from its
///   spaces what it gives to its bars.
pub(super) fn guardAfterDigit<const N: usize>(
    row: &BitArray,
    digitEnd: usize,
    whiteFirst: bool,
    pattern: &[u32; N],
) -> Result<[usize; 2]> {
    let [start, end] = STAND_IN.findGuardPattern(row, digitEnd, whiteFirst, pattern)?;

    let mut digit = [0_u32; 4];
    one_d_reader::record_pattern_in_reverse(row, digitEnd, &mut digit)?;
    let module = digit.iter().sum::<u32>() as f32 / DIGIT_MODULES;

    let gap = (start - digitEnd) as f32;
    let width = pattern.iter().sum::<u32>() as f32 * module;
    let off = ((end - start) as f32 - width).abs();
    if gap <= MAX_INDIVIDUAL_VARIANCE * module && off < MAX_AVG_VARIANCE * width {
        Ok([start, end])
    } else {
        Err(Exceptions::NOT_FOUND)
    }
}

/// The middle guard of an EAN-13 or an EAN-8, after the digit ending at `digitEnd`: the one
/// [`guardAfterDigit`] finds, or else the one a speck has cut, at its place ([`runsAtAGuard`]).
///
/// Fewer runs than the pattern has are not taken for it, as they are for the last guard. No light
/// follows a middle guard to tell it from the bars of a digit, so more wrong numbers would be read.
pub(super) fn middleGuard(row: &BitArray, digitEnd: usize) -> Result<[usize; 2]> {
    guardAfterDigit(row, digitEnd, true, &MIDDLE_PATTERN).or_else(|error| {
        runsAtAGuard(row, digitEnd, MIDDLE_PATTERN.len(), Runs::areCutBySpeck).ok_or(error)
    })
}

/// The last guard of an EAN or a UPC-A, after the digit ending at `digitEnd`: the one
/// [`guardAfterDigit`] finds, if light follows it, or else the one that a speck has cut or that
/// blur has closed, at its place ([`runsAtAGuard`]) and with light after it.
///
/// A guard that blur has closed is little more than a wide bar, and other symbols are full of
/// those: a row that crosses an ITF can pass for a UPC-A up to one of them, on a sharp print too.
/// So the light after it has to be wider than a space of a symbol is ([`LIGHT_AFTER_ONE_BAR`]),
/// and a space of the guard or of the digits has to show the blur ([`THINNED_BY_BLUR`]).
///
/// The end pattern of a UPC-E is held to its bars and spaces: the left half of an EAN-13 has the
/// bars of a UPC-E, and that pattern is all that tells one from the other.
fn lastGuard(row: &BitArray, digitEnd: usize) -> Result<[usize; 2]> {
    let guard = guardAfterDigit(row, digitEnd, false, &START_END_PATTERN);
    if guard.as_ref().is_ok_and(|guard| lightFollows(row, guard)) {
        return guard;
    }
    runsAtAGuard(row, digitEnd, START_END_PATTERN.len(), |runs| {
        let light = if runs.areCutBySpeck() {
            runs.guard[1] - runs.guard[0]
        } else if runs.areClosedByBlur() && runs.thinnest <= THINNED_BY_BLUR {
            (LIGHT_AFTER_ONE_BAR * runs.module) as usize
        } else {
            return false;
        };
        lightAfter(row, runs.guard[1], light.max(runs.guard[1] - runs.guard[0]))
    })
    .map_or(guard, Ok)
}

/// Digits whose modules say where a guard ends, and their runs of pixels.
const DIGITS_BEFORE: usize = 4;
const RUNS_BEFORE: usize = 4 * DIGITS_BEFORE;

/// Pixels of a module under which one bar is not taken for a last guard closed by blur. A digit is
/// then a pixel or two from another. Without this limit more symbols are read, and now and then a
/// wrong number.
const LEAST_MODULE_OF_A_CLOSED_GUARD: f32 = 1.5;

/// Modules of light after a last guard closed by blur. The widest space of a digit has four, and so
/// have those of a Code 128; the wide ones of an ITF, a Code 39 or a Codabar have fewer.
const LIGHT_AFTER_ONE_BAR: f32 = 5.0;

/// The widest that the thinnest space of a guard closed by blur and of the digits before it may be,
/// in modules. What closes the space of the guard takes from every space: on a sharp print one of a
/// module is as wide as a module, or wider.
const THINNED_BY_BLUR: f32 = 0.9;

/// The runs of pixels after a digit, up to one that may end a guard.
struct Runs {
    guard: [usize; 2],
    count: usize,
    /// Bars and spaces of the guard, a module each.
    modules: usize,
    /// Pixels of a module of the digits before.
    module: f32,
    /// Modules by which the runs are wider than the guard, or narrower when below zero.
    off: f32,
    /// Modules of the thinnest run of the digits before and of the guard, of those of the colour the
    /// digits end with: the spaces, for a last guard.
    thinnest: f32,
}

impl Runs {
    /// A speck makes three runs of a bar or of a space, and leaves the guard as wide as it was.
    fn areCutBySpeck(&self) -> bool {
        self.count > self.modules && self.off.abs() <= MAX_INDIVIDUAL_VARIANCE
    }

    /// Light lies on one side of the last guard, so blur closes its space sooner than those of a
    /// digit: its two bars are one, or the space is thinner than a guard may have it. The guard has
    /// then grown on its two sides, by no more than [`guardAfterDigit`] allows.
    fn areClosedByBlur(&self) -> bool {
        self.count <= self.modules
            && (-MAX_INDIVIDUAL_VARIANCE..=MAX_AVG_VARIANCE * self.modules as f32)
                .contains(&self.off)
            && (self.count > 1 || self.module >= LEAST_MODULE_OF_A_CLOSED_GUARD)
    }
}

/// A guard whose pattern is gone, by its place: of the runs after `digitEnd` that `fit`, those that
/// end nearest to `modules` modules after it.
///
/// The modules are those of the four digits before the guard. One digit is a pixel or two off, a
/// third of a guard where the modules are small.
fn runsAtAGuard(
    row: &BitArray,
    digitEnd: usize,
    modules: usize,
    fit: impl Fn(&Runs) -> bool,
) -> Option<[usize; 2]> {
    let size = row.get_size();
    if digitEnd >= size {
        return None;
    }
    let mut before = [0_u32; RUNS_BEFORE];
    one_d_reader::record_pattern_in_reverse(row, digitEnd, &mut before).ok()?;
    let module = before.iter().sum::<u32>() as f32 / (DIGITS_BEFORE as f32 * DIGIT_MODULES);
    let mut thinnest = before.iter().rev().step_by(2).min().copied()?;

    let mut nearest: Option<Runs> = None;
    let mut end = digitEnd;
    for count in 1.. {
        let start = end;
        end = if row.get(end) {
            row.getNextUnset(end)
        } else {
            row.getNextSet(end)
        };
        if count % 2 == 0 {
            thinnest = thinnest.min((end - start) as u32);
        }
        let off = (end - digitEnd) as f32 / module - modules as f32;
        if end >= size || off > MAX_AVG_VARIANCE * modules as f32 {
            break;
        }
        let guard = [digitEnd, end];
        let runs = Runs {
            guard,
            count,
            modules,
            module,
            off,
            thinnest: thinnest as f32 / module,
        };
        // a guard ends on a run of the colour it starts with
        if count % 2 == 1
            && nearest
                .as_ref()
                .is_none_or(|nearest| off.abs() < nearest.off.abs())
            && fit(&runs)
        {
            nearest = Some(runs);
        }
    }
    nearest.map(|runs| runs.guard)
}

/// Whether the row holds light after `guard`, at least as wide as it. The specification might want
/// more, but in practice this is the most a row can be counted on for.
fn lightFollows(row: &BitArray, &[start, end]: &[usize; 2]) -> bool {
    lightAfter(row, end, end - start)
}

/// Whether so many pixels of the row from `end` on are light, and one more is in the row.
fn lightAfter(row: &BitArray, end: usize, pixels: usize) -> bool {
    let quietEnd = end + pixels;
    quietEnd < row.get_size() && row.isRange(end, quietEnd, false).unwrap_or(false)
}

/**
 * <p>Encapsulates functionality and implementation that is common to UPC and EAN families
 * of one-dimensional barcodes.</p>
 *
 * @author dswitkin@google.com (Daniel Switkin)
 * @author Sean Owen
 * @author alasdair@google.com (Alasdair Mackintosh)
 */
pub trait UPCEANReader: OneDReader {
    fn find_start_guard_pattern(&self, row: &BitArray) -> Result<[usize; 2]> {
        let mut foundStart = false;
        let mut startRange = [0; 2];
        let mut nextStart = 0;
        let mut counters = [0_u32; 3];
        while !foundStart {
            counters.fill(0);

            startRange = self.findGuardPatternWithCounters(
                row,
                nextStart,
                false,
                &START_END_PATTERN,
                &mut counters,
            )?;
            let start = startRange[0];
            nextStart = startRange[1];

            // Make sure there is a quiet zone at least as big as the start pattern before the barcode.
            // If this check would run off the left edge of the image, do not accept this barcode,
            // as it is very likely to be a false positive.
            let quietStart = start as isize - (nextStart as isize - start as isize);
            if quietStart >= 0 {
                foundStart = row.isRange(quietStart as usize, start, false)?;
            }
        }

        Ok(startRange)
    }

    /**
     * <p>Like {@link #decodeRow(int, BitArray, Map)}, but
     * allows caller to inform method about where the UPC/EAN start pattern is
     * found. This allows this to be computed once and reused across many implementations.</p>
     *
     * @param rowNumber row index into the image
     * @param row encoding of the row of the barcode image
     * @param startGuardRange start/end column where the opening start pattern was found
     * @param hints optional hints that influence decoding
     * @return {@link RXingResult} encapsulating the result of decoding a barcode in the row
     * @throws NotFoundException if no potential barcode is found
     * @throws ChecksumException if a potential barcode is found but does not pass its checksum
     * @throws FormatException if a potential barcode is found but format is invalid
     */
    fn decodeRowWithGuardRange(
        &self,
        rowNumber: u32,
        row: &BitArray,
        startGuardRange: &[usize; 2],
        hints: &crate::DecodeHints,
    ) -> Result<RXingResult> {
        let resultPointCallback = &hints.NeedResultPointCallback;
        let mut symbologyIdentifier = 0;

        if let Some(cb) = resultPointCallback {
            cb(point(
                (startGuardRange[0] + startGuardRange[1]) as f32 / 2.0,
                rowNumber as f32,
            ));
        }

        let mut result = String::new();
        let endStart = self.decodeMiddle(row, startGuardRange, &mut result)?;

        if let Some(cb) = resultPointCallback {
            cb(point(endStart as f32, rowNumber as f32));
        }

        let endRange = self.decodeEnd(row, endStart)?;

        if let Some(cb) = resultPointCallback {
            cb(point(
                (endRange[0] + endRange[1]) as f32 / 2.0,
                rowNumber as f32,
            ));
        }

        // Make sure there is a quiet zone at least as big as the end pattern after the barcode.
        if !lightFollows(row, &endRange) {
            return Err(Exceptions::NOT_FOUND);
        }

        let resultString = result;

        // UPC/EAN should never be less than 8 chars anyway
        if resultString.chars().count() < 8 {
            return Err(Exceptions::FORMAT);
        }

        if !self.checkChecksum(&resultString)? {
            return Err(Exceptions::CHECKSUM);
        }

        let left = (startGuardRange[1] + startGuardRange[0]) as f32 / 2.0;
        let right: f32 = (endRange[1] + endRange[0]) as f32 / 2.0;
        let format = self.getBarcodeFormat();
        let mut decodeRXingResult = RXingResult::new(
            &resultString,
            Vec::new(), // no natural byte representation for these barcodes
            vec![
                point(left, rowNumber as f32),
                point(right, rowNumber as f32),
            ],
            format,
        );

        let mut extensionLength = 0;

        let mut attempt = || -> Result<()> {
            let extensionRXingResult =
                UPC_EAN_EXTENSION_SUPPORT.decodeRow(rowNumber, row, endRange[1])?;

            decodeRXingResult.putMetadata(
                RXingResultMetadataType::UPC_EAN_EXTENSION,
                RXingResultMetadataValue::UpcEanExtension(
                    extensionRXingResult.getText().to_owned(),
                ),
            );
            decodeRXingResult.putAllMetadata(extensionRXingResult.getRXingResultMetadata().clone());
            decodeRXingResult.addPoints(&mut extensionRXingResult.getPoints().to_vec());
            extensionLength = extensionRXingResult.getText().chars().count();
            Ok(())
        };

        let _try_result = attempt();

        if let Some(allowedExtensions) = &hints.AllowedEanExtensions {
            let mut valid = false;
            for length in allowedExtensions {
                if extensionLength == *length as usize {
                    valid = true;
                    break;
                }
            }
            if !valid {
                return Err(Exceptions::NOT_FOUND);
            }
        }

        if format == BarcodeFormat::EAN_13 || format == BarcodeFormat::UPC_A {
            let countryID = EAN_MANUFACTURER_SUPPORT.lookupCountryIdentifier(&resultString);
            if let Some(cid) = countryID {
                decodeRXingResult.putMetadata(
                    RXingResultMetadataType::POSSIBLE_COUNTRY,
                    RXingResultMetadataValue::PossibleCountry(cid.to_owned()),
                );
            }
        }

        if format == BarcodeFormat::EAN_8 {
            symbologyIdentifier = 4;
        }

        decodeRXingResult.putMetadata(
            RXingResultMetadataType::SYMBOLOGY_IDENTIFIER,
            RXingResultMetadataValue::SymbologyIdentifier(format!("]E{symbologyIdentifier}")),
        );

        Ok(decodeRXingResult)
    }

    /**
     * @param s string of digits to check
     * @return {@link #checkStandardUPCEANChecksum(CharSequence)}
     * @throws FormatException if the string does not contain only digits
     */
    fn checkChecksum(&self, s: &str) -> Result<bool> {
        checkStandardUPCEANChecksum(s)
    }

    fn decodeEnd(&self, row: &BitArray, endStart: usize) -> Result<[usize; 2]> {
        lastGuard(row, endStart)
    }

    fn findGuardPattern<const N: usize>(
        &self,
        row: &BitArray,
        rowOffset: usize,
        whiteFirst: bool,
        pattern: &[u32; N],
    ) -> Result<[usize; 2]> {
        self.findGuardPatternWithCounters(row, rowOffset, whiteFirst, pattern, &mut [0u32; N])
    }

    /**
     * @param row row of black/white values to search
     * @param rowOffset position to start search
     * @param whiteFirst if true, indicates that the pattern specifies white/black/white/...
     * pixel counts, otherwise, it is interpreted as black/white/black/...
     * @param pattern pattern of counts of number of black and white pixels that are being
     * searched for as a pattern
     * @param counters array of counters, as long as pattern, to re-use
     * @return start/end horizontal offset of guard pattern, as an array of two ints
     * @throws NotFoundException if pattern is not found
     */
    fn findGuardPatternWithCounters<const N: usize>(
        &self,
        row: &BitArray,
        rowOffset: usize,
        whiteFirst: bool,
        pattern: &[u32; N],
        counters: &mut [u32; N],
    ) -> Result<[usize; 2]> {
        let width = row.get_size();
        let rowOffset = if whiteFirst {
            row.getNextUnset(rowOffset)
        } else {
            row.getNextSet(rowOffset)
        };
        let mut counterPosition = 0;
        let mut patternStart = rowOffset;
        let patternLength = N;
        let mut isWhite = whiteFirst;
        for x in rowOffset..width {
            // for (int x = rowOffset; x < width; x++) {
            if row.get(x) != isWhite {
                counters[counterPosition] += 1;
            } else {
                if counterPosition == patternLength - 1 {
                    if one_d_reader::pattern_match_variance(
                        counters,
                        pattern,
                        MAX_INDIVIDUAL_VARIANCE,
                    ) < MAX_AVG_VARIANCE
                    {
                        return Ok([patternStart, x]);
                    }
                    patternStart += (counters[0] + counters[1]) as usize;

                    counters.copy_within(2..(counterPosition - 1 + 2), 0);

                    counters[counterPosition - 1] = 0;
                    counters[counterPosition] = 0;
                    counterPosition -= 1;
                } else {
                    counterPosition += 1;
                }
                counters[counterPosition] = 1;
                isWhite = !isWhite;
            }
        }

        Err(Exceptions::NOT_FOUND)
    }

    /**
     * Attempts to decode a single UPC/EAN-encoded digit.
     *
     * @param row row of black/white values to decode
     * @param counters the counts of runs of observed black/white/black/... values
     * @param rowOffset horizontal offset to start decoding from
     * @param patterns the set of patterns to use to decode -- sometimes different encodings
     * for the digits 0-9 are used, and this indicates the encodings for 0 to 9 that should
     * be used
     * @return horizontal offset of first pixel beyond the decoded digit
     * @throws NotFoundException if digit cannot be decoded
     */
    fn decodeDigit(
        &self,
        row: &BitArray,
        counters: &mut [u32; 4],
        rowOffset: usize,
        patterns: &[[u32; 4]],
    ) -> Result<usize> {
        one_d_reader::record_pattern(row, rowOffset, counters)?;
        let mut bestVariance = MAX_AVG_VARIANCE; // worst variance we'll accept
        let mut bestMatch = -1_isize;
        let max = patterns.len();
        for (i, pattern) in patterns.iter().enumerate().take(max) {
            let variance: f32 =
                one_d_reader::pattern_match_variance(counters, pattern, MAX_INDIVIDUAL_VARIANCE);
            if variance < bestVariance {
                bestVariance = variance;
                bestMatch = i as isize;
            }
        }
        if bestMatch >= 0 {
            Ok(bestMatch as usize)
        } else {
            Err(Exceptions::NOT_FOUND)
        }
    }

    /**
     * Get the format of this decoder.
     *
     * @return The 1D format.
     */
    fn getBarcodeFormat(&self) -> BarcodeFormat;

    /**
     * Subclasses override this to decode the portion of a barcode between the start
     * and end guard patterns.
     *
     * @param row row of black/white values to search
     * @param startRange start/end offset of start guard pattern
     * @param resultString {@link StringBuilder} to append decoded chars to
     * @return horizontal offset of first pixel after the "middle" that was decoded
     * @throws NotFoundException if decoding could not complete successfully
     */
    fn decodeMiddle(
        &self,
        row: &BitArray,
        startRange: &[usize; 2],
        resultString: &mut String,
    ) -> Result<usize>;
}

pub(crate) struct StandInStruct;
impl UPCEANReader for StandInStruct {
    fn getBarcodeFormat(&self) -> BarcodeFormat {
        unimplemented!()
    }

    fn decodeMiddle(
        &self,
        _row: &BitArray,
        _startRange: &[usize; 2],
        _resultString: &mut String,
    ) -> Result<usize> {
        unimplemented!()
    }
}
impl OneDReader for StandInStruct {
    fn decode_row(
        &mut self,
        _rowNumber: u32,
        _row: &BitArray,
        _hints: &crate::DecodeHints,
    ) -> Result<RXingResult> {
        unimplemented!()
    }
}

impl Reader for StandInStruct {
    fn decode<B: Binarizer>(&mut self, _image: &mut crate::BinaryBitmap<B>) -> Result<RXingResult> {
        unimplemented!()
    }

    fn decode_with_hints<B: Binarizer>(
        &mut self,
        _image: &mut crate::BinaryBitmap<B>,
        _hints: &crate::DecodeHints,
    ) -> Result<RXingResult> {
        unimplemented!()
    }
}

pub(crate) const STAND_IN: StandInStruct = StandInStruct {};
