//! Ordering of `NumericPrefixWithSuffix` for leading numbers too large for a `u64`.

use std::cmp::Ordering;

use moon_util::NumericPrefixWithSuffix;

/// Compares two strings the way a caller sorting by numeric prefix does.
fn compare(left: &str, right: &str) -> Ordering {
    NumericPrefixWithSuffix::from_numeric_prefixed_str(left)
        .cmp(&NumericPrefixWithSuffix::from_numeric_prefixed_str(right))
}

/// Catches `from_numeric_prefixed_str` discarding a digit run that overflows `u64`: two different
/// numbers would compare equal, and a map keyed by the type would merge them.
#[test]
fn numeric_prefix_past_u64_keeps_its_value() {
    assert_eq!(
        compare("88888888888888888888", "99999999999999999999"),
        Ordering::Less
    );
}

/// Catches ordering oversized numbers as text or as numberless strings: a sorted list would show
/// 10^20 before 99999999999999999999, or a long number after the names.
#[test]
fn numeric_prefixes_past_u64_sort_by_value_between_smaller_numbers_and_text() {
    // By hand: 2 < u64::MAX < u64::MAX + 1 < 99999999999999999999 < 10^20, then text.
    let expected = [
        "2",
        "18446744073709551615",
        "18446744073709551616",
        "99999999999999999999-a",
        "99999999999999999999-b",
        "100000000000000000000",
        "-text",
        "text",
    ];
    let mut sorted = expected;
    sorted.reverse();
    sorted.sort_by_key(|s| NumericPrefixWithSuffix::from_numeric_prefixed_str(s));
    assert_eq!(sorted, expected);
}

/// Catches comparing oversized digit runs without trimming leading zeros: the padded smaller number
/// would count as longer and sort last, and equal values would differ, unlike "01" and "1".
#[test]
fn leading_zeros_do_not_change_a_numeric_prefix_past_u64() {
    assert_eq!(
        compare("00088888888888888888888", "99999999999999999999"),
        Ordering::Less
    );
    assert_eq!(
        NumericPrefixWithSuffix::from_numeric_prefixed_str("00099999999999999999999-a"),
        NumericPrefixWithSuffix::from_numeric_prefixed_str("99999999999999999999-a")
    );
}
