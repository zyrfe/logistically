//! Help with saved games: collections with no order of their own written in the order of
//! their keys, so that the same state always makes the same bytes and two games can be
//! compared by them. Used as `#[serde(serialize_with = "...")]`; they read back as usual.
use serde::{Serialize, Serializer};
use std::collections::{BinaryHeap, HashMap, HashSet};

pub fn sorted_map<K: Serialize + Ord, V: Serialize, H, S: Serializer>(map: &HashMap<K, V, H>, to: S) -> Result<S::Ok, S::Error> {
    let mut entries: Vec<(&K, &V)> = map.iter().collect();
    entries.sort_unstable_by(|a, b| a.0.cmp(b.0));
    to.collect_map(entries)
}

pub fn sorted_set<T: Serialize + Ord, H, S: Serializer>(set: &HashSet<T, H>, to: S) -> Result<S::Ok, S::Error> {
    let mut items: Vec<&T> = set.iter().collect();
    items.sort_unstable();
    to.collect_seq(items)
}

pub fn sorted_heap<T: Serialize + Ord, S: Serializer>(heap: &BinaryHeap<T>, to: S) -> Result<S::Ok, S::Error> {
    let mut items: Vec<&T> = heap.iter().collect();
    items.sort_unstable();
    to.collect_seq(items)
}
