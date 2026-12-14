//! The resident tile cache: `N` × 512 B of terrain, plus the one-entry directory memo that keeps a
//! bilinear query from re-reading the directory for every corner.
//!
//! This value must never live on a stack. At `N = 4` it is about 2.1 KB and the nRF54L's async
//! tasks run on about 36 KB. Place it once, in a `static` or the reserved region the device
//! `ptr::write`s its `App` into, and hand out `&mut`. [`TileCache::new`] is `const` precisely so a
//! `static` lands in `.bss`.
//!
//! Recency is a monotonic tick stamped on each access and eviction picks the lowest stamp: real
//! LRU rather than a clock hand, because a single bilinear sample can touch four tiles at a cell
//! corner and a round-robin hand would evict the tile the next corner needs.

use obc_formats::obct::TILE_BYTES;

/// A slot holds one tile keyed by its absolute halfword offset in the file. `0` is the empty key,
/// because no tile can start at 0: the header does.
const EMPTY: u32 = 0;

/// `N` tile slots plus the last-resolved cell offset. Bound to one [`TerrainReader`] parse by
/// [`adopt`](TileCache::adopt), so a cache carried across a file switch cannot cross-serve another
/// file's bytes: the keys are file offsets, which mean different things in different files.
pub struct TileCache<const N: usize> {
    tiles: [[u8; TILE_BYTES]; N],
    /// Absolute halfword offset of the tile in each slot, or [`EMPTY`].
    keys: [u32; N],
    stamps: [u32; N],
    tick: u32,
    /// The parse generation the resident slots belong to; `0` is never live, so a fresh cache
    /// adopts on first use.
    generation: u32,
    /// The last directory lookup that found a present cell. A bilinear query reads up to four
    /// corners out of the same cell and a route walks in a straight line, so one entry removes
    /// essentially every repeat directory read.
    cell_memo: Option<(u32, u32, u32)>,
    hits: u32,
    misses: u32,
}

impl<const N: usize> Default for TileCache<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> TileCache<N> {
    /// A fresh, empty cache. `const`, so it can initialize a `static` directly.
    pub const fn new() -> Self {
        TileCache {
            tiles: [[0u8; TILE_BYTES]; N],
            keys: [EMPTY; N],
            stamps: [0; N],
            tick: 0,
            generation: 0,
            cell_memo: None,
            hits: 0,
            misses: 0,
        }
    }

    /// Drop every resident tile and the directory memo, touching no backing buffer.
    pub fn clear(&mut self) {
        self.keys = [EMPTY; N];
        self.stamps = [0; N];
        self.tick = 0;
        self.cell_memo = None;
        self.hits = 0;
        self.misses = 0;
    }

    /// Bind to a parse generation, clearing first if the cache last served a different one. Every
    /// sample calls it, which is what makes a forgotten clear on a file switch impossible.
    pub(crate) fn adopt(&mut self, generation: u32) {
        if self.generation != generation {
            self.clear();
            self.generation = generation;
        }
    }

    /// The resident tile at absolute halfword offset `key`, or `None` on a miss.
    pub(crate) fn get(&mut self, key: u32) -> Option<&[u8; TILE_BYTES]> {
        let slot = self.keys.iter().position(|&k| k == key && k != EMPTY)?;
        self.tick = self.tick.wrapping_add(1);
        self.stamps[slot] = self.tick;
        self.hits += 1;
        Some(&self.tiles[slot])
    }

    /// Reserve the slot a tile at `key` will be filled into: the empty slot if there is one, else
    /// the least recently used. The key is stamped immediately, so a failed fill must be undone
    /// with [`invalidate`](Self::invalidate).
    pub(crate) fn reserve(&mut self, key: u32) -> (usize, &mut [u8; TILE_BYTES]) {
        // `tick` wraps only after billions of accesses, and the worst a wrap does is evict a warm
        // tile once.
        let slot = lru_victim(self.keys.iter().zip(&self.stamps).map(|(&k, &stamp)| (k == EMPTY, stamp)));
        self.tick = self.tick.wrapping_add(1);
        self.stamps[slot] = self.tick;
        self.keys[slot] = key;
        self.misses += 1;
        (slot, &mut self.tiles[slot])
    }

    /// Drop a reserved slot whose fill failed, so a short read can never be served as terrain.
    pub(crate) fn invalidate(&mut self, slot: usize) {
        self.keys[slot] = EMPTY;
        self.stamps[slot] = 0;
    }

    pub(crate) fn tile(&self, slot: usize) -> &[u8; TILE_BYTES] {
        &self.tiles[slot]
    }

    /// The memoized offset of cell `(i, j)`, if it is the last one resolved.
    pub(crate) fn memo(&self, cell_i: u32, cell_j: u32) -> Option<u32> {
        match self.cell_memo {
            Some((i, j, offset)) if i == cell_i && j == cell_j => Some(offset),
            _ => None,
        }
    }

    /// Remember a resolved present cell. Absent cells are not memoized: they cost one directory
    /// read and caching them would need a second sentinel for no measurable gain.
    pub(crate) fn remember(&mut self, cell_i: u32, cell_j: u32, offset: u32) {
        self.cell_memo = Some((cell_i, cell_j, offset));
    }

    /// Resident-tile hits and misses since the last [`clear`](Self::clear): the number that tells
    /// a caller whether its walk has the locality the slot budget assumes.
    pub fn stats(&self) -> (u32, u32) {
        (self.hits, self.misses)
    }
}

/// Evict the first empty slot, then the oldest stamp, breaking ties by slot order.
fn lru_victim(slots: impl Iterator<Item = (bool, u32)>) -> usize {
    let mut victim = 0usize;
    let mut lowest: Option<u32> = None;
    for (i, (empty, stamp)) in slots.enumerate() {
        if empty {
            return i;
        }
        if lowest.as_ref().is_none_or(|low| stamp < *low) {
            lowest = Some(stamp);
            victim = i;
        }
    }
    victim
}
