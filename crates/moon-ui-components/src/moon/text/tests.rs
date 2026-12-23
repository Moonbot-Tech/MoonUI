//! Unit tests for the width-bounded text fitting helpers.

use super::{fit_text_to_width, fit_text_with_suffix};

/// Sum hand-picked glyph advances, so every expected width below is plain addition.
///
/// Ellipsis 5, space 4, caret 6, `i` 3, `Ж` 12, any other glyph 10.
fn glyph_width(text: &str) -> f32 {
    text.chars()
        .map(|ch| match ch {
            '…' => 5.0,
            ' ' => 4.0,
            '▾' => 6.0,
            'i' => 3.0,
            'Ж' => 12.0,
            _ => 10.0,
        })
        .sum()
}

/// Catches changing `text.rs:fit_text_to_width` so a menu or segment label is cut while it still
/// fits, overruns its ceiling, keeps a gap before the ellipsis, or skips past a wide glyph.
#[test]
fn fit_text_to_width_cuts_at_the_last_glyph_that_fits() {
    for (text, max_width, expected, expected_width) in [
        // Exactly at the ceiling: untouched.
        ("ab", 20.0, "ab", 20.0),
        ("", 0.0, "", 0.0),
        // The prefix may fill the budget left by the ellipsis exactly, and not one pixel more.
        ("abcd", 35.0, "abc…", 35.0),
        ("abcd", 34.0, "ab…", 25.0),
        // A space that ends the prefix is dropped before the ellipsis.
        ("ab cd", 29.0, "ab…", 25.0),
        // The first glyph over budget ends the prefix even when a later one would fit.
        ("abii", 20.0, "a…", 15.0),
        ("ЖЖЖ", 30.0, "ЖЖ…", 29.0),
        // Too narrow for the ellipsis itself: it is still returned, with its real width.
        ("ab", 3.0, "…", 5.0),
        ("", -1.0, "…", 5.0),
    ] {
        assert_eq!(
            fit_text_to_width(text, max_width, glyph_width),
            (expected.to_string(), expected_width),
            "{text:?} in {max_width}"
        );
    }
}

/// Catches changing `text.rs:fit_text_with_suffix` so a narrow dropdown trigger loses its caret or
/// the caret pushes the label past the trigger's edge.
#[test]
fn fit_text_with_suffix_reserves_room_for_the_suffix() {
    for (text, max_width, expected, expected_width) in [
        ("ab", 30.0, "ab ▾", 30.0),
        ("abcd", 45.0, "abc… ▾", 45.0),
        ("abcd", 44.0, "ab… ▾", 35.0),
        ("ab cd", 39.0, "ab… ▾", 35.0),
        ("ab", 3.0, "… ▾", 15.0),
    ] {
        assert_eq!(
            fit_text_with_suffix(text, " ▾", max_width, glyph_width),
            (expected.to_string(), expected_width),
            "{text:?} in {max_width}"
        );
    }
}
