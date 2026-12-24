//! Integration tests for `SumTree::find_exact`.

use moon_sum_tree::{Bias, ContextLessSummary, Item, SumTree};

/// An item that adds `width` to the tree's running count.
#[derive(Clone, Debug, PartialEq)]
struct Span {
    index: usize,
    width: usize,
}

/// The summed width of the items, used as both the summary and the seek dimension.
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

impl Item for Span {
    type Summary = Count;

    fn summary(&self, _: ()) -> Count {
        Count(self.width)
    }
}

/// Builds a tree of `len` items, each `width` wide.
fn tree_of(len: usize, width: usize) -> SumTree<Span> {
    SumTree::from_iter((0..len).map(|index| Span { index, width }), ())
}

/// Catches `find_iterate` skipping a child that ends exactly at the target under
/// `Bias::Right`: the item closing a leaf is then never found, so a lookup fails
/// or succeeds depending on how the tree happened to be built.
///
/// Counted by hand: with one-wide items, item `t - 1` spans `t - 1..t` and is the
/// only one ending at `t`. Two hundred items need two internal levels, so targets
/// cross both leaf and inner-node boundaries. The tree's own end is left out:
/// `Bias::Right` deliberately finds nothing there.
#[test]
fn find_exact_with_right_bias_finds_the_item_closing_a_leaf() {
    for len in [30, 200] {
        let tree = tree_of(len, 1);
        for target in 1..len {
            let (start, end, item) = tree.find_exact::<Count, _>((), &Count(target), Bias::Right);
            assert_eq!(
                (start.0, end.0, item.map(|item| item.index)),
                (target - 1, target, Some(target - 1)),
                "tree of {len}, target {target}"
            );
        }
    }
}

/// Catches `find_iterate` scanning on to the end of the leaf after it has passed
/// the target: a caller reading the position of a failed lookup is then told a
/// place that lies beyond what it searched for.
///
/// Counted by hand: two-wide items end only at even counts, so an odd target
/// falls inside an item and matches none; that item starts at `target - 1`.
#[test]
fn find_exact_without_a_match_stops_before_the_target() {
    let len = 30;
    let tree = tree_of(len, 2);
    for bias in [Bias::Left, Bias::Right] {
        for target in (1..len * 2).step_by(2) {
            let (start, end, item) = tree.find_exact::<Count, _>((), &Count(target), bias);
            assert_eq!(
                (start.0, end.0, item),
                (target - 1, target - 1, None),
                "{bias:?}, target {target}"
            );
        }
    }
}
