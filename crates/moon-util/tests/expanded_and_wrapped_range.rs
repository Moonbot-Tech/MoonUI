//! `expanded_and_wrapped_usize_range` widens a range on a ring of indices.

use moon_util::expanded_and_wrapped_usize_range;

/// Collects the indices yielded for `range` widened by `before` and `after` on a
/// ring of ten.
fn on_ring_of_ten(range: std::ops::Range<usize>, before: usize, after: usize) -> Vec<usize> {
    expanded_and_wrapped_usize_range(range, before, after, 10).collect()
}

/// Catches comparing the wrapped tail with the original range instead of the
/// expanded one: a caller would then handle the indices in the overlap twice.
/// By hand, `2..3` widened by 5 is `-3..8`, that is 7, 8, 9, 0, .., 7 modulo 10,
/// and `7..8` widened by 5 is `2..13`, that is 2, .., 9, 0, 1, 2.
#[test]
fn expanded_range_that_meets_its_own_wrap_yields_each_index_once() {
    let all = (0..10).collect::<Vec<usize>>();
    assert_eq!(on_ring_of_ten(2..3, 5, 5), all, "start wraps");
    assert_eq!(on_ring_of_ten(7..8, 5, 5), all, "end wraps");
}

/// Catches an overlap check that is too eager: `-1..7` leaves out 7 and 8, and
/// `3..11` leaves out 1 and 2, so neither may collapse to the whole ring.
#[test]
fn expanded_range_short_of_its_own_wrap_keeps_the_gap() {
    assert_eq!(on_ring_of_ten(2..3, 3, 4), [0, 1, 2, 3, 4, 5, 6, 9]);
    assert_eq!(on_ring_of_ten(7..8, 4, 3), [0, 3, 4, 5, 6, 7, 8, 9]);
}
