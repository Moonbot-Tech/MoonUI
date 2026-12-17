use super::{TextRangeMarker, marked_text_ranges_by};

/// Catches `marked_text_ranges_by` swapping the bounds of the wrong marker kind or mis-pairing
/// offsets: a `Range` must come back start-to-end, a `ReverseRange` end-to-start, an `Empty`
/// marker as an empty range at its position, all against the text with every marker removed.
///
/// Hand computation for `a[b]c<d>e|f`: the unmarked text is `abcdef`; `[` sits at byte 1, `]` at
/// 2, `<` at 3, `>` at 4 and `|` at 5 of it.
#[allow(clippy::reversed_empty_ranges)]
#[test]
fn each_marker_kind_yields_its_range_shape() {
    let (text, ranges) = marked_text_ranges_by(
        "a[b]c<d>e|f",
        vec![
            TextRangeMarker::Empty('|'),
            TextRangeMarker::Range('[', ']'),
            TextRangeMarker::ReverseRange('<', '>'),
        ],
    );

    assert_eq!(text, "abcdef");
    assert_eq!(ranges.len(), 3);
    assert_eq!(ranges[&TextRangeMarker::Empty('|')], vec![5..5]);
    assert_eq!(ranges[&TextRangeMarker::Range('[', ']')], vec![1..2]);
    assert_eq!(ranges[&TextRangeMarker::ReverseRange('<', '>')], vec![4..3]);
}

/// Catches a rewrite that pairs the n-th start with anything but the n-th end, or that loses the
/// ranges of one marker pair when another pair overlaps it.
///
/// Hand computation: `[ab][c]` unmarks to `abc` with `[` at 0 and 2, `]` at 2 and 3; `[a(b]c)`
/// unmarks to `abc` with `[` at 0, `(` at 1, `]` at 2 and `)` at 3.
#[allow(clippy::reversed_empty_ranges)]
#[test]
fn repeated_and_overlapping_pairs_match_in_order() {
    let (text, ranges) = marked_text_ranges_by("[ab][c]", vec![('[', ']').into()]);
    assert_eq!(text, "abc");
    assert_eq!(ranges[&TextRangeMarker::Range('[', ']')], vec![0..2, 2..3]);

    let (text, ranges) = marked_text_ranges_by(
        "[a(b]c)",
        vec![
            TextRangeMarker::Range('[', ']'),
            TextRangeMarker::ReverseRange('(', ')'),
        ],
    );
    assert_eq!(text, "abc");
    assert_eq!(ranges[&TextRangeMarker::Range('[', ']')], vec![0..2]);
    assert_eq!(ranges[&TextRangeMarker::ReverseRange('(', ')')], vec![3..1]);
}

/// Catches a rewrite that panics or invents a range for a requested marker absent from the text:
/// every requested marker still gets an entry, empty.
#[test]
fn absent_markers_yield_empty_lists() {
    let (text, ranges) = marked_text_ranges_by(
        "abc",
        vec![
            TextRangeMarker::Empty('|'),
            TextRangeMarker::Range('[', ']'),
            TextRangeMarker::ReverseRange('<', '>'),
        ],
    );

    assert_eq!(text, "abc");
    assert_eq!(ranges.len(), 3);
    assert!(ranges[&TextRangeMarker::Empty('|')].is_empty());
    assert!(ranges[&TextRangeMarker::Range('[', ']')].is_empty());
    assert!(ranges[&TextRangeMarker::ReverseRange('<', '>')].is_empty());
}

/// Catches dropping the balance check for forward ranges: one start with no end must panic.
#[test]
#[should_panic(expected = "marked ranges are unbalanced")]
fn unbalanced_forward_range_panics() {
    marked_text_ranges_by("[ab", vec![TextRangeMarker::Range('[', ']')]);
}

/// Catches dropping the balance check for reverse ranges: one end with no start must panic.
#[test]
#[should_panic(expected = "marked ranges are unbalanced")]
fn unbalanced_reverse_range_panics() {
    marked_text_ranges_by("ab>", vec![TextRangeMarker::ReverseRange('<', '>')]);
}

/// Catches dropping the order check for forward ranges: an end before its start must panic.
#[test]
#[should_panic(expected = "marked ranges must be disjoint")]
fn forward_range_ending_before_its_start_panics() {
    marked_text_ranges_by("]a[", vec![TextRangeMarker::Range('[', ']')]);
}

/// Catches dropping the order check for reverse ranges: an end before its start must panic.
#[test]
#[should_panic(expected = "marked ranges must be disjoint")]
fn reverse_range_ending_before_its_start_panics() {
    marked_text_ranges_by(">a<", vec![TextRangeMarker::ReverseRange('<', '>')]);
}
