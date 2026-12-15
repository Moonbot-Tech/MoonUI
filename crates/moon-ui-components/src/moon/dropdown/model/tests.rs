//! Characterization coverage for the menu-row constructors in `dropdown/model.rs`.

use super::{MenuLayoutFingerprint, MoonMenuItem, MoonMenuItemKind};
use crate::moon::MoonTone;

/// Assert that `item` is the documented default ordinary row: enabled, actionable, default tone,
/// unselected, unchecked, not emphasized, no trailing label, no submenu, no handler, and no per-row
/// close override. Expected values come from the constructors' doc comments ("an enabled ordinary
/// menu row", "a default actionable menu row") and from the builder setters that switch each flag on.
fn assert_default_ordinary_row(item: &MoonMenuItem) {
    assert_eq!(item.kind, MoonMenuItemKind::Item);
    assert_eq!(item.right_label, None);
    assert_eq!(item.tone, MoonTone::Default);
    assert!(!item.selected);
    assert!(!item.checked);
    assert!(!item.emphasized);
    assert!(!item.disabled);
    assert!(item.actionable);
    assert_eq!(item.submenu.len(), 0);
    assert_eq!(item.submenu.layout, MenuLayoutFingerprint::new());
    assert!(item.on_click.is_none());
    assert_eq!(item.closes_menu, None);
}

/// Catches `MoonMenuItem::new` and `MoonMenuItem::with_key` drifting apart in a row default (for
/// example, a new field defaulted differently in one constructor), or `with_key` swapping its key
/// and label. Either would make `new("Copy")` rows look, select or close the menu differently
/// from `with_key("copy", "Copy")` rows, and a swap would report the label text to selection
/// callbacks.
#[test]
fn new_and_with_key_build_the_same_default_ordinary_row() {
    let by_label = MoonMenuItem::new("Copy");
    assert_eq!(by_label.key().as_ref(), "Copy");
    assert_eq!(by_label.label.as_ref(), "Copy");
    assert_default_ordinary_row(&by_label);

    let by_key = MoonMenuItem::with_key("copy-id", "Copy");
    assert_eq!(by_key.key().as_ref(), "copy-id");
    assert_eq!(by_key.label.as_ref(), "Copy");
    assert_default_ordinary_row(&by_key);
}
