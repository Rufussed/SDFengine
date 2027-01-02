//! Hash maps and sets that go through their contents in the same order every time the game runs, and on every computer:
//! the order in which they came in, except that the last one takes the place of one that is removed.
//! That keeps the simulation repeatable, which the ones of the standard library wouldn't.

use foldhash::fast::{FixedState, FoldHasher};
use std::hash::BuildHasher;

pub type HashMap<K, V> = indexmap::IndexMap<K, V, SameOrder>;
pub type HashSet<T> = indexmap::IndexSet<T, SameOrder>;

/// Any number will do. This is the one that Bevy uses.
const STATE: FixedState = FixedState::with_seed(0x95EE_04C4_0326_B278);

#[derive(Clone, Copy, Default)]
pub struct SameOrder;

impl BuildHasher for SameOrder {
    type Hasher = FoldHasher<'static>;

    fn build_hasher(&self) -> Self::Hasher {
        STATE.build_hasher()
    }
}
