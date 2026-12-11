//! Integration tests for the public `SumTree` cursor.

use moon_sum_tree::{Bias, ContextLessSummary, Item, SumTree};

#[derive(Clone, Debug, PartialEq)]
struct Num(usize);

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Count(usize);

impl ContextLessSummary for Count {
    fn zero() -> Self {
        Self::default()
    }

    fn add_summary(&mut self, other: &Self) {
        self.0 += other.0;
    }
}

impl Item for Num {
    type Summary = Count;

    fn summary(&self, _: ()) -> Count {
        Count(1)
    }
}

/// Catches `seek_forward`, `slice` and `suffix` treating a cursor that `prev`
/// moved off the front as if it were past the end: the cursor jumps to the end
/// with its position still zero, so `seek_forward` finds nothing and `suffix`
/// returns an empty tree although every item lies ahead of it.
///
/// The expected values are counted by hand: items `0..len` each count one, so
/// seeking `Count(2)` with `Bias::Right` lands on item `2` at position 2, and
/// the suffix of a cursor in front of the first item is all `len` items, the
/// same items `next` from that state walks through.
#[test]
fn seeking_forward_after_prev_off_the_front_starts_from_the_first_item() {
    // 3 items fit in one leaf; 40 items need an internal root.
    for len in [3, 40] {
        let tree = SumTree::from_iter((0..len).map(Num), ());

        let mut cursor = tree.cursor::<Count>(());
        cursor.next();
        cursor.prev();
        assert_eq!(
            cursor.item(),
            None,
            "tree of {len}: not in front of the first item"
        );
        cursor.seek_forward(&Count(2), Bias::Right);
        assert_eq!(
            cursor.start(),
            &Count(2),
            "tree of {len}: seek_forward position"
        );
        assert_eq!(
            cursor.item(),
            Some(&Num(2)),
            "tree of {len}: seek_forward item"
        );

        let mut cursor = tree.cursor::<Count>(());
        cursor.next();
        cursor.prev();
        let suffix = cursor.suffix();
        assert_eq!(
            suffix.iter().map(|num| num.0).collect::<Vec<_>>(),
            (0..len).collect::<Vec<_>>(),
            "tree of {len}: suffix"
        );
    }
}
