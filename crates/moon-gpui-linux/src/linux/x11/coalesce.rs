//! Which entries of an event batch a later entry of the same batch has overtaken.
//!
//! Free of every X type so that it, and its test, compile on any host: see
//! `display/geometry.rs`.

use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
};

/// For each entry, whether a later entry carries the same key.
///
/// An entry with no key is never superseded. Of the entries sharing a key only the last one is
/// current: the batch was read from the server in one go, so the earlier ones describe a state
/// that was already replaced when the first of them was looked at.
pub(crate) fn superseded<K: Eq + Hash>(keys: &[Option<K>]) -> Vec<bool> {
    let mut seen = HashSet::new();
    let mut marks = vec![false; keys.len()];
    for (index, key) in keys.iter().enumerate().rev() {
        if let Some(key) = key {
            marks[index] = !seen.insert(key);
        }
    }
    marks
}

/// The keys whose entries do not all carry the value of that key's last entry.
///
/// Once `superseded` drops the earlier entries, the kept one alone no longer shows that the
/// value changed within the batch: a batch `B, A` keeps `A`, which can equal what the key held
/// before the batch.
pub(crate) fn changed_within<K: Eq + Hash + Clone, V: Eq>(
    entries: &[Option<(K, V)>],
) -> HashSet<K> {
    let mut last = HashMap::new();
    let mut changed = HashSet::new();
    for (key, value) in entries.iter().rev().flatten() {
        if *last.entry(key).or_insert(value) != value {
            changed.insert(key.clone());
        }
    }
    changed
}

#[cfg(test)]
mod tests;
