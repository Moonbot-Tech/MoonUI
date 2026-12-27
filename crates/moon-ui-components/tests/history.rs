//! Pins how `History::undo` and `History::redo` move grouped changes between the two stacks.

use gpui_component::history::{History, HistoryItem};

/// A change named by `id`; the history assigns its `version`.
#[derive(Clone, Debug, PartialEq)]
struct Change {
    id: u32,
    version: usize,
}

impl HistoryItem for Change {
    /// Returns the version the history assigned.
    fn version(&self) -> usize {
        self.version
    }

    /// Stores the version the history assigns on push.
    fn set_version(&mut self, version: usize) {
        self.version = version;
    }
}

/// Pushes a change named `id` onto `history`.
fn push(history: &mut History<Change>, id: u32) {
    history.push(Change { id, version: 0 });
}

/// Returns the ids of `changes` in order.
fn ids(changes: &[Change]) -> Vec<u32> {
    changes.iter().map(|change| change.id).collect()
}

/// Returns the ids one undo or redo step reported, or `None` when it had nothing to do.
fn step_ids(step: Option<Vec<Change>>) -> Option<Vec<u32>> {
    step.map(|changes| ids(&changes))
}

/// Catches `History::undo` or `History::redo` splitting a group or reversing its order, which
/// would make one undo of a burst of typing restore only part of it or apply it backwards.
#[test]
fn a_group_moves_whole_and_newest_first() {
    let mut history = History::new();
    push(&mut history, 1);
    history.start_grouping();
    push(&mut history, 2);
    push(&mut history, 3);
    history.end_grouping();
    push(&mut history, 4);

    assert_eq!(step_ids(history.undo()), Some(vec![4]));
    assert_eq!(step_ids(history.undo()), Some(vec![3, 2, 1]));
    assert_eq!(step_ids(history.undo()), None);
    assert_eq!(ids(history.undos()), Vec::<u32>::new());
    assert_eq!(ids(history.redos()), vec![4, 3, 2, 1]);

    assert_eq!(step_ids(history.redo()), Some(vec![1, 2, 3]));
    assert_eq!(ids(history.undos()), vec![1, 2, 3]);
    assert_eq!(ids(history.redos()), vec![4]);
    assert_eq!(step_ids(history.redo()), Some(vec![4]));
    assert_eq!(step_ids(history.redo()), None);
    assert_eq!(ids(history.undos()), vec![1, 2, 3, 4]);
}

/// Catches the group walk stopping at the first change of another version. A grouped push after
/// an undo reuses the undone change's version, so redoing can leave a foreign change between two
/// of one group; a step takes everything down to the group's oldest change, in both directions.
#[test]
fn a_step_reaches_past_a_foreign_change_inside_its_group() {
    let mut history = History::new();
    push(&mut history, 1);
    push(&mut history, 2);
    history.undo();
    history.undo();
    history.start_grouping();
    push(&mut history, 3);
    history.end_grouping();
    history.redo();
    history.redo();
    assert_eq!(ids(history.undos()), vec![3, 1, 2]);

    assert_eq!(step_ids(history.undo()), Some(vec![2, 1, 3]));
    assert_eq!(ids(history.redos()), vec![2, 1, 3]);
    assert_eq!(step_ids(history.redo()), Some(vec![3, 1, 2]));
    assert_eq!(ids(history.undos()), vec![3, 1, 2]);
}
