//! One copy of `core`'s unstable sort per element type for the index sorts of the map overlays and
//! Peak View.

use core::cmp::Ordering;

/// `slice::sort_unstable_by` with the comparison behind a `dyn`. `core` generates its sort once per
/// comparison closure; through this, every sort of a `[T]` shares one copy. It is the same
/// algorithm with the same comparisons, so it gives the same order, for an indirect call per
/// comparison.
// Out of line: inlined, the `dyn` resolves at each caller and the sort is generated for each again.
#[inline(never)]
pub(crate) fn sort_unstable_dyn<T>(v: &mut [T], compare: &dyn Fn(&T, &T) -> Ordering) {
    v.sort_unstable_by(compare);
}
