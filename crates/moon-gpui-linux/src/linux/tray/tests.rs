use super::{escape_menu_label, rgba_to_argb};

/// Catches handing RGBA to the host as is: the protocol reads the first byte as alpha, so an
/// opaque red icon would be drawn as a transparent hole.
#[test]
fn opaque_red_rgba_becomes_argb_with_alpha_first() {
    assert_eq!(rgba_to_argb(&[255, 0, 0, 255]), vec![255, 255, 0, 0]);
}

/// Catches forgetting the escape: "auto_buy" would show as "autobuy" with an underlined b.
#[test]
fn an_underscore_in_a_menu_label_is_shown_literally() {
    assert_eq!(escape_menu_label("auto_buy"), "auto__buy");
}
