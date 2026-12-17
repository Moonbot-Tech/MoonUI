use super::{TOOLTIP_CAPACITY, escape_menu_label, rgba_to_bgra, tooltip_utf16};

/// Catches cutting the hover text at 128 units or dropping the terminator: `szTip` would then
/// carry no NUL and the shell reads past the field into whatever follows in the struct.
#[test]
fn a_long_tooltip_keeps_127_units_and_the_terminator() {
    let tip = tooltip_utf16(&"x".repeat(500));
    assert_eq!(tip[TOOLTIP_CAPACITY - 2], u16::from(b'x'));
    assert_eq!(tip[TOOLTIP_CAPACITY - 1], 0);
}

/// Catches truncating by `u16` count alone: a character outside the BMP straddling the limit
/// would leave a lone high surrogate, which the shell draws as a replacement box.
#[test]
fn a_surrogate_pair_is_never_split_at_the_limit() {
    // 126 single-unit characters, then one two-unit character that does not fit in 127.
    let text = format!("{}{}", "a".repeat(126), '\u{1F600}');
    let tip = tooltip_utf16(&text);
    assert_eq!(tip[125], u16::from(b'a'));
    assert_eq!(tip[126], 0, "the emoji must be dropped whole, not halved");
}

/// Catches forgetting the escape: Windows would swallow the `&` of "Buy & Sell" and turn the
/// character after it into a keyboard mnemonic.
#[test]
fn an_ampersand_in_a_menu_label_is_shown_literally() {
    assert_eq!(escape_menu_label("Buy & Sell"), "Buy && Sell");
}

/// Catches passing RGBA straight into the DIB: a red icon would come out blue.
#[test]
fn red_rgba_becomes_red_bgra() {
    assert_eq!(rgba_to_bgra(&[255, 0, 0, 128]), vec![0, 0, 255, 128]);
}
