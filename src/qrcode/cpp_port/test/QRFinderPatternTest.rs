use crate::qrcode::{
    cpp_port::detector::FindFinderPatterns,
    pattern_index::tests::{compared, mixed_page, page_of_patterns, undivided},
};

#[test]
fn a_pattern_is_compared_with_those_near_it() {
    let page = page_of_patterns(1_000);
    let (comparisons, patterns) = compared(|| FindFinderPatterns(&page, true, 0));
    let patterns = patterns.len();
    assert!(patterns > 12_000, "{patterns} patterns");
    assert!(
        comparisons < 50 * patterns,
        "{comparisons} comparisons for {patterns} patterns"
    );
}

#[test]
fn the_patterns_are_those_found_by_comparing_with_all() {
    let mut patterns = 0;
    for seed in 1..=60 {
        let page = mixed_page(seed);
        for try_harder in [false, true] {
            let found = FindFinderPatterns(&page, try_harder, 0);
            let all = undivided(|| FindFinderPatterns(&page, try_harder, 0));
            assert_eq!(found, all, "page {seed}");
            patterns += found.len();
        }
    }
    assert!(patterns > 5_000, "{patterns} patterns");
}
