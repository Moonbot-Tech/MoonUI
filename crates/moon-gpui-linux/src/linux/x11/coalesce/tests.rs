use std::collections::HashSet;

use super::{changed_within, superseded};

#[test]
fn only_the_last_entry_of_each_key_survives() {
    // Two windows resized in one batch, with unrelated events between their sizes.
    let keys = [
        Some('a'),
        None,
        Some('b'),
        Some('a'),
        None,
        Some('b'),
        Some('b'),
    ];
    assert_eq!(
        superseded(&keys),
        [true, false, true, false, false, true, false]
    );
}

#[test]
fn a_batch_with_one_entry_per_key_loses_nothing() {
    assert_eq!(superseded(&[Some(1), None, Some(2)]), [false, false, false]);
    assert_eq!(superseded::<u32>(&[]), Vec::<bool>::new());
}

/// Catches the client deciding "was this window resized in the batch?" from the kept entry
/// alone: after `superseded` drops `B` from a batch `B, A`, the kept `A` can equal the size the
/// window had before, so `set_bounds` would take the real event's frame-relative origin as a
/// move's and report the window at the root's corner, on the wrong monitor (issue #165).
#[test]
fn a_size_that_returns_to_the_first_one_within_a_batch_is_still_a_change() {
    // Window 'a' is resized out to 640x480 and back to 300x200 in one batch; 'b' carries the
    // same size twice (two moves), 'c' a single entry. Only 'a' changed size within the batch.
    let entries = [
        Some(('a', (640, 480))),
        Some(('b', (100, 100))),
        Some(('a', (300, 200))),
        None,
        Some(('b', (100, 100))),
        Some(('c', (50, 50))),
    ];
    assert_eq!(changed_within(&entries), HashSet::from(['a']));
}
