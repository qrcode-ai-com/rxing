use std::sync::{Arc, Mutex};

use super::{FinderPattern, FinderPatternFinder};
use crate::{
    DecodeHints, Point,
    common::BitMatrix,
    qrcode::pattern_index::tests::{compared, mixed_page, numbers, page_of_patterns, undivided},
};

/// Every center found on `page` where it was first seen, those kept, and the three chosen.
fn find(page: &BitMatrix) -> (Vec<Point>, Vec<FinderPattern>, Option<[FinderPattern; 3]>) {
    let hints = DecodeHints {
        TryHarder: Some(true),
        ..Default::default()
    };
    let first_seen = Arc::new(Mutex::new(Vec::new()));
    let seen = first_seen.clone();
    let mut finder = FinderPatternFinder::with_callback(
        page,
        Some(Arc::new(move |at| seen.lock().unwrap().push(at))),
    );
    let chosen = finder.find(&hints).ok();
    let chosen = chosen.map(|three| {
        [
            *three.getBottomLeft(),
            *three.getTopLeft(),
            *three.getTopRight(),
        ]
    });
    let centers = finder.getPossibleCenters().clone();
    let first_seen = first_seen.lock().unwrap().clone();
    (first_seen, centers, chosen)
}

#[test]
fn a_center_is_compared_with_those_near_it() {
    let page = page_of_patterns(1_000);
    let (comparisons, (centers, ..)) = compared(|| find(&page));
    let centers = centers.len();
    assert!(centers > 12_000, "{centers} centers");
    assert!(
        comparisons < 4_000 * centers,
        "{comparisons} comparisons for {centers} centers"
    );
}

#[test]
fn the_centers_are_those_found_by_comparing_with_all() {
    let (mut centers, mut chosen) = (0, 0);
    for seed in 1..=60 {
        let page = mixed_page(seed);
        let found = find(&page);
        assert_eq!(found, undivided(|| find(&page)), "page {seed}");
        centers += found.0.len();
        chosen += usize::from(found.2.is_some());
    }
    assert!(
        centers > 2_000 && chosen > 30,
        "{centers} centers, {chosen} chosen"
    );
}

#[test]
fn a_center_seen_again_joins_the_first_one_that_is_about_the_same() {
    let (mut again, mut several) = (0, 0);
    for seed in 1..=40 {
        let mut next = numbers(seed);
        let page = BitMatrix::new(300, 200).unwrap();
        let mut finder = FinderPatternFinder::new(&page);
        let mut kept: Vec<FinderPattern> = Vec::new();
        for _ in 0..400 {
            let (i, j, size) = (next(200), next(300), 1.0 + next(9));
            finder.keepCenter(i, j, size);
            let same = |center: &FinderPattern| center.aboutEquals(size, i, j);
            several += usize::from(kept.iter().filter(|center| same(center)).count() > 1);
            if let Some(center) = kept.iter_mut().find(|center| same(center)) {
                *center = center.combineEstimate(i, j, size);
                again += 1;
            } else {
                kept.push(FinderPattern::new(j, i, size));
            }
        }
        assert_eq!(*finder.getPossibleCenters(), kept, "centers {seed}");
    }
    assert!(
        again > 3_000 && several > 400,
        "{again} seen again, {several} of several"
    );
}
