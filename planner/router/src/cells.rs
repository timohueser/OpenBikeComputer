//! The format [`FORMAT`] of the route package: read views over the bytes of the cell directory and of the parts
//! of a cell, the block layouts that the writer shares, and the geometry record of a road.
//!
//! Each read checks its offsets against the slice and gives `InvalidData` outside it, so a view
//! over damaged bytes never panics.

use crate::closures::{Closure, Kind, Set};
use crate::cost::CostBasis;
use crate::model::{Point, Road, Surface};
use crate::{Error, Result};

pub const FORMAT: u32 = 11;
pub const MAGIC: [u8; 8] = *b"OBCROUTE";
/// The magic of the install marker `install.bin`.
pub const INSTALL_MAGIC: [u8; 8] = *b"OBCRINST";
/// The bytes of the directory header.
pub const HEADER: usize = 64;
pub const MAX_LEVELS: usize = 8;
pub const MAX_GROUPS: usize = 32;
/// The bytes of a part entry of a cell record.
pub const PART: usize = 72;
/// The part number of the topology and of the geometry; profile group `g` is part `2 + g`.
pub const TOPOLOGY: usize = 0;
pub const GEOMETRY: usize = 1;
/// A road whose `length_m` is above this is a long road.
pub const LONG_ROAD_M: u32 = 10_000;
/// The bytes of a part header, of a level-1 record of the topology and of the geometry, of an
/// upper record, of a road reference, of a long-list record and of a class entry.
pub const PART_HEADER: usize = 24;
pub const TOPOLOGY_RECORD: usize = 28;
pub const GEOMETRY_RECORD: usize = 32;
pub const UPPER_RECORD: usize = 24;
pub const REFERENCE: usize = 8;
pub const LONG_RECORD: usize = 20;
pub const CLASS_ENTRY: usize = 24;

#[cold]
pub(crate) fn invalid(what: impl std::fmt::Display) -> Error {
    Error::InvalidData(format!("Invalid route cell data: {what}"))
}

/// `at` rounded up to a multiple of `to`.
pub fn align(at: usize, to: usize) -> usize {
    at.div_ceil(to) * to
}

/// `at + count * size`, or `InvalidData` when it passes 64 bits. Each position and size of a view
/// is a u64 from this, so a damaged field gives an error on each target and never wraps.
fn offset(at: u64, count: u64, size: u64) -> Result<u64> {
    count.checked_mul(size).and_then(|n| n.checked_add(at)).ok_or_else(|| invalid("a size above 64 bits"))
}

/// `at` rounded up to a multiple of `to`.
fn aligned(at: u64, to: u8) -> Result<u64> {
    let to = u64::from(to);
    offset(0, at.div_ceil(to), to)
}

/// The narrowest width whose all-ones value is above `max`, the largest finite value of a column;
/// width 1 for a column with no finite value.
pub fn width(max: Option<u32>) -> u8 {
    match max {
        Some(max) if max >= 0xFFFF => 4,
        Some(max) if max >= 0xFF => 2,
        _ => 1,
    }
}

/// The all-ones value of `width`.
pub fn all_ones(width: u8) -> u32 {
    u32::MAX >> (32 - 8 * u32::from(width))
}

/// The bytes from `at` to `at + len`.
fn slice(bytes: &[u8], at: u64, len: u64) -> Result<&[u8]> {
    let end = at.checked_add(len).ok_or_else(|| invalid("a size above 64 bits"))?;
    let range = usize::try_from(at).ok().zip(usize::try_from(end).ok());
    range.and_then(|(at, end)| bytes.get(at..end)).ok_or_else(|| invalid("an offset outside the part"))
}

/// A column of `width`-byte unsigned integers. A search reads many values of the columns of one
/// cell, so it finds each column once.
#[derive(Clone, Copy, Debug)]
pub struct Column<'a> {
    pub bytes: &'a [u8],
    pub width: u8,
}

impl<'a> Column<'a> {
    pub fn values(self) -> impl Iterator<Item = u32> + 'a {
        self.bytes
            .chunks_exact(self.width.into())
            .map(|value| value.iter().rev().fold(0, |value, &byte| value << 8 | u32::from(byte)))
    }

    /// Value `index`; `InvalidData` outside the column.
    #[inline]
    pub fn get(&self, index: u32) -> Result<u32> {
        let index = index as usize;
        let value = match self.width {
            1 => self.bytes.get(index).map(|&value| value.into()),
            2 => self.bytes.as_chunks::<2>().0.get(index).map(|&value| u16::from_le_bytes(value).into()),
            _ => self.bytes.as_chunks::<4>().0.get(index).map(|&value| u32::from_le_bytes(value)),
        };
        value.ok_or_else(|| invalid("a value outside its column"))
    }

    /// Value `index`, or `None` for all-ones.
    #[inline]
    pub fn finite(&self, index: u32) -> Result<Option<u32>> {
        let value = self.get(index)?;
        Ok((value != all_ones(self.width)).then_some(value))
    }
}

/// The column of `count` values of `width` bytes at `at`.
fn column(bytes: &[u8], at: u64, count: u64, width: u8) -> Result<Column<'_>> {
    Ok(Column { bytes: slice(bytes, at, offset(0, count, width.into())?)?, width })
}

/// The unsigned integer of `width` bytes at `at`.
pub fn int(bytes: &[u8], at: u64, width: u8) -> Result<u32> {
    let field = slice(bytes, at, width.into())?;
    Ok(field.iter().rev().fold(0, |value, &byte| value << 8 | u32::from(byte)))
}

fn u32_at(bytes: &[u8], at: u64) -> Result<u32> {
    int(bytes, at, 4)
}

fn i32_at(bytes: &[u8], at: u64) -> Result<i32> {
    Ok(u32_at(bytes, at)? as i32)
}

fn bounds_at(bytes: &[u8], at: u64) -> Result<[i32; 4]> {
    Ok([i32_at(bytes, at)?, i32_at(bytes, at + 4)?, i32_at(bytes, at + 8)?, i32_at(bytes, at + 12)?])
}

fn byte(bytes: &[u8], at: u64) -> Result<u8> {
    Ok(slice(bytes, at, 1)?[0])
}

fn hash_at(bytes: &[u8], at: u64) -> Result<[u8; 32]> {
    Ok(slice(bytes, at, 32)?.try_into().unwrap())
}

/// Fails unless `count` items of `size` bytes from `at` lie in `bytes`.
fn within(bytes: &[u8], at: u64, count: u64, size: u64) -> Result<()> {
    (offset(at, count, size)? <= bytes.len() as u64).then_some(()).ok_or_else(|| invalid("a section outside the part"))
}

/// The offset `start` and the size up to `end`, which a view checked against its part.
fn range(start: u64, end: u64) -> Result<(u32, u32)> {
    let size = end.checked_sub(start).and_then(|size| u32::try_from(size).ok());
    u32::try_from(start).ok().zip(size).ok_or_else(|| invalid("a block of 4 GiB"))
}

/// The bits of a cell ID below `level`, for the ID field widths `level_bits`, level 1 first.
pub fn below(level_bits: &[u8], level: usize) -> u32 {
    let bits: u32 = level_bits.iter().take(level.saturating_sub(1)).map(|&b| u32::from(b)).sum();
    if bits >= 32 {
        u32::MAX
    } else {
        (1 << bits) - 1
    }
}

/// One part entry of a cell record. An absent part is all zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Part {
    /// SHA-256 of the published object.
    pub object: [u8; 32],
    pub object_bytes: u32,
    /// SHA-256 of the part: the installed file.
    pub sha256: [u8; 32],
    pub bytes: u32,
}

impl Part {
    pub fn absent(&self) -> bool {
        *self == Part::default()
    }
}

/// One cell record of the directory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub level: u8,
    /// The cell ID, with zero bits below its level.
    pub id: u32,
    /// The run-time ID of its first road, and its road count.
    pub first_road: u32,
    pub roads: u32,
    /// West, south, east, north in microdegrees: the union of the boxes of its level-1 cells.
    pub bounds: [i32; 4],
    /// The union of the boxes of the long roads of a download cell; all zero without one.
    pub long_bounds: [i32; 4],
    /// Topology, geometry, then each profile group.
    pub parts: Vec<Part>,
}

impl Cell {
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.extend([self.level, 0, 0, 0]);
        for value in [self.id, self.first_road, self.roads] {
            out.extend(value.to_le_bytes());
        }
        for value in self.bounds.iter().chain(&self.long_bounds) {
            out.extend(value.to_le_bytes());
        }
        for part in &self.parts {
            out.extend(part.object);
            out.extend(part.object_bytes.to_le_bytes());
            out.extend(part.sha256);
            out.extend(part.bytes.to_le_bytes());
        }
    }
}

/// The bytes of a cell record of a directory with `groups` profile groups.
pub fn record_bytes(groups: usize) -> usize {
    48 + PART * (2 + groups)
}

/// The header fields of the directory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub levels: u8,
    pub download_level: u8,
    pub groups: u8,
    /// The bit count of the ID field of each level, level 1 first.
    pub level_bits: [u8; MAX_LEVELS],
    pub cells: u32,
    pub roads: u32,
    /// SHA-256 of `package.json`.
    pub info: [u8; 32],
}

impl Header {
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.extend(MAGIC);
        out.extend(FORMAT.to_le_bytes());
        out.extend([self.levels, self.download_level, self.groups, 0]);
        out.extend(self.level_bits);
        out.extend(self.cells.to_le_bytes());
        out.extend(self.roads.to_le_bytes());
        out.extend(self.info);
    }
}

/// The cell directory, `directory.bin`.
#[derive(Clone, Copy, Debug)]
pub struct Directory<'a> {
    pub(crate) bytes: &'a [u8],
    pub header: Header,
    pub(crate) downloads: usize,
}

impl<'a> Directory<'a> {
    /// Checks the header, the size, and that the download cells come first, then the upper cells
    /// by level.
    pub fn new(bytes: &'a [u8]) -> Result<Self> {
        if bytes.len() < HEADER || bytes[..8] != MAGIC || u32_at(bytes, 8)? != FORMAT {
            return Err(invalid("not a directory of format 11"));
        }
        let level_bits: [u8; MAX_LEVELS] = bytes[16..24].try_into().unwrap();
        let header = Header {
            levels: bytes[12],
            download_level: bytes[13],
            groups: bytes[14],
            level_bits,
            cells: u32_at(bytes, 24)?,
            roads: u32_at(bytes, 28)?,
            info: hash_at(bytes, 32)?,
        };
        let bits: u32 = level_bits[..usize::from(header.levels).min(MAX_LEVELS)].iter().map(|&b| u32::from(b)).sum();
        let size = offset(HEADER as u64, header.cells.into(), record_bytes(header.groups.into()) as u64)?;
        if !(1..=MAX_LEVELS as u8).contains(&header.levels)
            || !(1..=header.levels).contains(&header.download_level)
            || usize::from(header.groups) > MAX_GROUPS
            || bits > 32
            || bytes.len() as u64 != size
        {
            return Err(invalid("a bad directory header"));
        }
        let mut directory = Self { bytes, header, downloads: 0 };
        let levels: Vec<u8> = (0..directory.len()).map(|index| directory.level(index)).collect();
        directory.downloads = levels.iter().take_while(|&&level| level == header.download_level).count();
        if !levels[directory.downloads..].is_sorted()
            || levels.iter().any(|&l| l < header.download_level || l > header.levels)
        {
            return Err(invalid("cell records out of order"));
        }
        Ok(directory)
    }

    pub fn len(&self) -> usize {
        self.header.cells as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The parts of each record: topology, geometry and the groups.
    pub fn parts(&self) -> usize {
        2 + usize::from(self.header.groups)
    }

    fn at(&self, index: usize) -> u64 {
        (HEADER + index * record_bytes(self.header.groups.into())) as u64
    }

    fn level(&self, index: usize) -> u8 {
        self.bytes[self.at(index) as usize]
    }

    /// Record `index`.
    pub fn cell(&self, index: usize) -> Result<Cell> {
        if index >= self.len() {
            return Err(invalid("a cell outside the directory"));
        }
        let at = self.at(index);
        let parts = (0..self.parts()).map(|part| self.part(index, part)).collect::<Result<_>>()?;
        Ok(Cell {
            level: self.level(index),
            id: u32_at(self.bytes, at + 4)?,
            first_road: u32_at(self.bytes, at + 8)?,
            roads: u32_at(self.bytes, at + 12)?,
            bounds: bounds_at(self.bytes, at + 16)?,
            long_bounds: bounds_at(self.bytes, at + 32)?,
            parts,
        })
    }

    /// Part entry `part` of record `index`.
    pub fn part(&self, index: usize, part: usize) -> Result<Part> {
        if index >= self.len() || part >= self.parts() {
            return Err(invalid("a part outside the directory"));
        }
        let at = self.at(index) + 48 + (part * PART) as u64;
        Ok(Part {
            object: hash_at(self.bytes, at)?,
            object_bytes: u32_at(self.bytes, at + 32)?,
            sha256: hash_at(self.bytes, at + 36)?,
            bytes: u32_at(self.bytes, at + 68)?,
        })
    }

    /// The `box` and the `long_box` of record `index`.
    pub fn boxes(&self, index: usize) -> Result<([i32; 4], [i32; 4])> {
        if index >= self.len() {
            return Err(invalid("a cell outside the directory"));
        }
        Ok((bounds_at(self.bytes, self.at(index) + 16)?, bounds_at(self.bytes, self.at(index) + 32)?))
    }

    /// The records of the download cells whose `box` meets `window`.
    pub fn meeting(&self, window: [i32; 4]) -> Result<Vec<usize>> {
        let mut records = Vec::new();
        for index in 0..self.downloads {
            if meets(self.boxes(index)?.0, window) {
                records.push(index);
            }
        }
        Ok(records)
    }

    fn field(&self, index: usize, at: u64) -> Result<u32> {
        u32_at(self.bytes, self.at(index) + at)
    }

    /// The number of download cells: the first records.
    pub fn downloads(&self) -> usize {
        self.downloads
    }

    /// The record of the download cell that holds the road with run-time ID `road`.
    pub fn download_of_road(&self, road: u32) -> Result<Option<usize>> {
        let (mut low, mut high) = (0, self.downloads);
        while low < high {
            let at = low + (high - low) / 2;
            if self.field(at, 8)? <= road {
                low = at + 1;
            } else {
                high = at;
            }
        }
        let Some(index) = low.checked_sub(1) else { return Ok(None) };
        Ok((road - self.field(index, 8)? < self.field(index, 12)?).then_some(index))
    }

    /// The bits of a cell ID below level `level`.
    pub fn below(&self, level: u8) -> u32 {
        below(&self.header.level_bits, level.into())
    }

    /// The record of the cell of `level` that holds the cell with ID `id`.
    pub fn find(&self, level: u8, id: u32) -> Result<Option<usize>> {
        let id = id & !self.below(level);
        let (start, end) =
            if level == self.header.download_level { (0, self.downloads) } else { (self.downloads, self.len()) };
        let key = |index: usize| Ok::<_, Error>((self.level(index), self.field(index, 4)?));
        let (mut low, mut high) = (start, end);
        while low < high {
            let at = low + (high - low) / 2;
            if key(at)? < (level, id) {
                low = at + 1;
            } else {
                high = at;
            }
        }
        Ok((low < end && key(low)? == (level, id)).then_some(low))
    }
}

/// Whether two boxes (west, south, east, north) share a point.
pub fn meets(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

/// The install marker `install.bin` of an install of `directory` with the profile groups `groups`
/// (bit `g` for group `g`) and the records `records`.
pub fn encode_marker(directory: &[u8], groups: u32, records: &[u32]) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let mut records = records.to_vec();
    records.sort_unstable();
    let mut marker = INSTALL_MAGIC.to_vec();
    marker.extend(Sha256::digest(directory));
    marker.extend(groups.to_le_bytes());
    marker.extend((records.len() as u32).to_le_bytes());
    records.iter().for_each(|record| marker.extend(record.to_le_bytes()));
    marker
}

/// The installed profile groups (bit `g` for group `g`) and the installed records that the
/// install marker `install.bin` names, when it names `directory`.
pub fn marker(directory: &[u8], marker: &[u8]) -> Result<(u32, Vec<u32>)> {
    use sha2::{Digest, Sha256};
    let wrong = || Error::InvalidData("install.bin does not name the directory".into());
    let count = u32_at(marker, 44).map_err(|_| wrong())?;
    if marker.len() as u64 != 48 + 4 * u64::from(count)
        || marker[..8] != INSTALL_MAGIC
        || marker[8..40] != Sha256::digest(directory)[..]
    {
        return Err(wrong());
    }
    let records = (0..u64::from(count)).map(|k| u32_at(marker, 48 + 4 * k)).collect::<Result<_>>()?;
    Ok((u32_at(marker, 40)?, records))
}

/// A road named by its download cell ID and its index in that cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reference {
    pub cell: u32,
    pub index: u32,
}

/// A level-1 record of the topology part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Level1 {
    pub id: u32,
    /// Its first road, as an index in the download cell.
    pub first_road: u32,
    pub roads: u32,
    pub turns: u32,
    pub block: u32,
    pub entering: u16,
    pub leaving: u16,
    pub first_width: u8,
    pub head_width: u8,
}

impl Level1 {
    pub fn encode(&self, out: &mut Vec<u8>) {
        for value in [self.id, self.first_road, self.roads, self.turns, self.block] {
            out.extend(value.to_le_bytes());
        }
        out.extend(self.entering.to_le_bytes());
        out.extend(self.leaving.to_le_bytes());
        out.extend([self.first_width, self.head_width, 0, 0]);
    }

    /// The offsets of the columns `head`, `leaving` and `departure` in the part, and the end of
    /// the block.
    fn columns(&self) -> Result<[u64; 4]> {
        let block = u64::from(self.block);
        let head = aligned(offset(block, u64::from(self.roads) + 1, self.first_width.into())?, self.head_width)?;
        let leaving = aligned(offset(head, self.turns.into(), self.head_width.into())?, 4)?;
        let departure = offset(leaving, self.leaving.into(), REFERENCE as u64)?;
        Ok([head, leaving, departure, offset(departure, self.entering.into(), 4)?])
    }
}

/// An upper record of the topology part: the two road lists of one cell above level 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Upper {
    pub level: u8,
    pub id: u32,
    pub entering_at: u32,
    pub entering: u32,
    pub leaving_at: u32,
    pub leaving: u32,
}

impl Upper {
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.extend([self.level, 0, 0, 0]);
        for value in [self.id, self.entering_at, self.entering, self.leaving_at, self.leaving] {
            out.extend(value.to_le_bytes());
        }
    }
}

/// Encodes a part header of five u32 fields and a zero.
pub fn part_header(fields: [u32; 5], out: &mut Vec<u8>) {
    for value in fields.into_iter().chain([0]) {
        out.extend(value.to_le_bytes());
    }
}

/// The topology part of a cell.
#[derive(Clone, Copy, Debug)]
pub struct Topology<'a> {
    bytes: &'a [u8],
    pub cells: u32,
    pub roads: u32,
    pub upper: u32,
    upper_at: u32,
}

impl<'a> Topology<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self> {
        let field = |k: u64| u32_at(bytes, 4 * k);
        let view = Self { bytes, cells: field(0)?, roads: field(1)?, upper: field(3)?, upper_at: field(4)? };
        within(bytes, PART_HEADER as u64, view.cells.into(), TOPOLOGY_RECORD as u64)?;
        within(bytes, view.upper_at.into(), view.upper.into(), UPPER_RECORD as u64)?;
        Ok(view)
    }

    pub fn level1(&self, index: u32) -> Result<Level1> {
        if index >= self.cells {
            return Err(invalid("a level-1 cell outside the part"));
        }
        let at = offset(PART_HEADER as u64, index.into(), TOPOLOGY_RECORD as u64)?;
        let field = |k: u64| u32_at(self.bytes, at + 4 * k);
        let cell = Level1 {
            id: field(0)?,
            first_road: field(1)?,
            roads: field(2)?,
            turns: field(3)?,
            block: field(4)?,
            entering: int(self.bytes, at + 20, 2)? as u16,
            leaving: int(self.bytes, at + 22, 2)? as u16,
            first_width: byte(self.bytes, at + 24)?,
            head_width: byte(self.bytes, at + 25)?,
        };
        if ![cell.first_width, cell.head_width].iter().all(|w| [1, 2, 4].contains(w)) {
            return Err(invalid("a bad column width"));
        }
        within(self.bytes, cell.columns()?[3], 0, 0)?;
        Ok(cell)
    }

    /// `first_road` of level-1 record `index`, without the other fields.
    pub fn first_road(&self, index: u32) -> Result<u32> {
        if index >= self.cells {
            return Err(invalid("a level-1 cell outside the part"));
        }
        u32_at(self.bytes, offset(PART_HEADER as u64, index.into(), TOPOLOGY_RECORD as u64)? + 4)
    }

    /// The columns `first` and `head` of `cell`.
    pub fn columns(&self, cell: &Level1) -> Result<[Column<'a>; 2]> {
        Ok([
            column(self.bytes, cell.block.into(), u64::from(cell.roads) + 1, cell.first_width)?,
            column(self.bytes, cell.columns()?[0], cell.turns.into(), cell.head_width)?,
        ])
    }

    /// The offset and the size of the block of `cell`.
    pub fn block(&self, cell: &Level1) -> Result<(u32, u32)> {
        range(cell.block.into(), cell.columns()?[3])
    }

    /// The offset and the size of the leaving list of `cell`.
    pub fn leaving_list(&self, cell: &Level1) -> Result<(u32, u32)> {
        let [_, leaving, departure, _] = cell.columns()?;
        range(leaving, departure)
    }

    /// The turns of road `road` of `cell`, counted from the first turn of the cell.
    pub fn turns(&self, cell: &Level1, road: u32) -> Result<std::ops::Range<u32>> {
        if road >= cell.roads {
            return Err(invalid("a road outside its cell"));
        }
        let at = offset(cell.block.into(), road.into(), cell.first_width.into())?;
        let (start, end) = (
            int(self.bytes, at, cell.first_width)?,
            int(self.bytes, at + u64::from(cell.first_width), cell.first_width)?,
        );
        if start > end || end > cell.turns {
            return Err(invalid("a bad turn range"));
        }
        Ok(start..end)
    }

    /// The target of turn `turn` of `cell`: a road of the cell below `roads`, else `roads` plus its
    /// index in the leaving list of the cell.
    pub fn head(&self, cell: &Level1, turn: u32) -> Result<u32> {
        if turn >= cell.turns {
            return Err(invalid("a turn outside its cell"));
        }
        let head = int(self.bytes, offset(cell.columns()?[0], turn.into(), cell.head_width.into())?, cell.head_width)?;
        if u64::from(head) >= u64::from(cell.roads) + u64::from(cell.leaving) {
            return Err(invalid("a turn target outside the cell"));
        }
        Ok(head)
    }

    /// Entry `k` of the leaving list of `cell`.
    pub fn leaving(&self, cell: &Level1, k: u32) -> Result<Reference> {
        if k >= u32::from(cell.leaving) {
            return Err(invalid("a leaving road outside the list"));
        }
        self.reference(cell.columns()?[1], k)
    }

    /// The level-1 cell ID of the departure junction of entering road `k` of `cell`.
    pub fn departure(&self, cell: &Level1, k: u32) -> Result<u32> {
        if k >= u32::from(cell.entering) {
            return Err(invalid("an entering road outside the list"));
        }
        u32_at(self.bytes, offset(cell.columns()?[2], k.into(), 4)?)
    }

    pub fn upper(&self, index: u32) -> Result<Upper> {
        if index >= self.upper {
            return Err(invalid("an upper record outside the part"));
        }
        let at = offset(self.upper_at.into(), index.into(), UPPER_RECORD as u64)?;
        let field = |k: u64| u32_at(self.bytes, at + 4 + 4 * k);
        let upper = Upper {
            level: byte(self.bytes, at)?,
            id: field(0)?,
            entering_at: field(1)?,
            entering: field(2)?,
            leaving_at: field(3)?,
            leaving: field(4)?,
        };
        within(self.bytes, upper.entering_at.into(), upper.entering.into(), REFERENCE as u64)?;
        within(self.bytes, upper.leaving_at.into(), upper.leaving.into(), REFERENCE as u64)?;
        Ok(upper)
    }

    /// Entry `k` of the list of road references at `at`.
    pub fn reference(&self, at: u64, k: u32) -> Result<Reference> {
        let at = offset(at, k.into(), REFERENCE as u64)?;
        Ok(Reference { cell: u32_at(self.bytes, at)?, index: u32_at(self.bytes, at + 4)? })
    }
}

/// Encodes a level-1 record of a group part: its block, its widths, and zero bytes to a multiple
/// of 4.
pub fn encode_group_cell(block: u32, turn_width: u8, class_width: u8, cost_widths: &[u8], out: &mut Vec<u8>) {
    let start = out.len();
    out.extend(block.to_le_bytes());
    out.extend([turn_width, class_width]);
    out.extend(cost_widths);
    out.resize(start + group_record(cost_widths.len()), 0);
}

/// The bytes of a level-1 record of a group part of `profiles` profiles.
pub fn group_record(profiles: usize) -> usize {
    align(6 + profiles, 4)
}

/// A level-1 record of a profile group part, with the counts of its topology record.
#[derive(Clone, Copy, Debug)]
pub struct GroupCell<'a> {
    pub roads: u32,
    pub turns: u32,
    pub block: u32,
    pub turn_width: u8,
    pub class_width: u8,
    pub cost_widths: &'a [u8],
    /// The offset of `classes` in the part.
    classes: u64,
}

impl GroupCell<'_> {
    /// The offset and the size of the block.
    pub fn span(&self) -> Result<(u32, u32)> {
        range(self.block.into(), self.allowed(self.cost_widths.len())?)
    }

    /// The offset of `costs` of profile `profile` in the part, or of the first `allowed` column
    /// for the profile count.
    fn costs(&self, profile: usize) -> Result<u64> {
        let mut at = offset(self.classes, self.roads.into(), self.class_width.into())?;
        for &width in &self.cost_widths[..profile] {
            at = offset(aligned(at, width)?, self.roads.into(), width.into())?;
        }
        match self.cost_widths.get(profile) {
            Some(&width) => aligned(at, width),
            None => Ok(at),
        }
    }

    fn allowed(&self, profile: usize) -> Result<u64> {
        offset(self.costs(self.cost_widths.len())?, profile as u64, u64::from(self.roads).div_ceil(8))
    }
}

/// A profile group part of a cell.
#[derive(Clone, Copy, Debug)]
pub struct Group<'a> {
    bytes: &'a [u8],
    pub cells: u32,
    pub upper: u32,
    pub profiles: u32,
    pub classes: u32,
    classes_at: u32,
    slots_at: u32,
}

impl<'a> Group<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self> {
        let field = |k: u64| u32_at(bytes, 4 * k);
        let view = Self {
            bytes,
            cells: field(0)?,
            upper: field(1)?,
            profiles: field(2)?,
            classes: field(3)?,
            classes_at: field(4)?,
            slots_at: field(5)?,
        };
        let profiles = u64::from(view.profiles);
        within(bytes, PART_HEADER as u64, view.cells.into(), (profiles + 6).div_ceil(4) * 4)?;
        within(bytes, view.classes_at.into(), view.classes.into(), CLASS_ENTRY as u64 * profiles)?;
        let slots = offset(0, profiles, u64::from(view.cells) + u64::from(view.upper))?;
        within(bytes, view.slots_at.into(), slots, 8)?;
        Ok(view)
    }

    /// The record of level-1 cell `index`, whose topology record is `cell`.
    pub fn level1(&self, index: u32, cell: &Level1) -> Result<GroupCell<'a>> {
        if index >= self.cells {
            return Err(invalid("a level-1 cell outside the part"));
        }
        let at = offset(PART_HEADER as u64, index.into(), group_record(self.profiles as usize) as u64)?;
        let widths = slice(self.bytes, at + 4, u64::from(self.profiles) + 2)?;
        if !widths.iter().all(|w| [1, 2, 4].contains(w)) {
            return Err(invalid("a bad column width"));
        }
        let block = u32_at(self.bytes, at)?;
        let turns_end = offset(block.into(), cell.turns.into(), widths[0].into())?;
        let group = GroupCell {
            roads: cell.roads,
            turns: cell.turns,
            block,
            turn_width: widths[0],
            class_width: widths[1],
            cost_widths: &widths[2..],
            classes: aligned(turns_end, widths[1])?,
        };
        within(self.bytes, group.allowed(widths.len() - 2)?, 0, 0)?;
        Ok(group)
    }

    /// The costs of the turns of `cell`; all-ones where the profiles of the group cannot use a turn.
    pub fn turns(&self, cell: &GroupCell) -> Result<Column<'a>> {
        column(self.bytes, cell.block.into(), cell.turns.into(), cell.turn_width)
    }

    /// The total costs of the roads of `cell` for profile `profile` of the group; all-ones where
    /// the profile excludes a road.
    pub fn costs(&self, cell: &GroupCell, profile: u32) -> Result<Column<'a>> {
        let width = *cell.cost_widths.get(profile as usize).ok_or_else(|| invalid("a profile outside the group"))?;
        column(self.bytes, cell.costs(profile as usize)?, cell.roads.into(), width)
    }

    /// The cost class of road `road` of `cell`.
    pub fn class(&self, cell: &GroupCell, road: u32) -> Result<u32> {
        if road >= cell.roads {
            return Err(invalid("a road outside its cell"));
        }
        let class = int(self.bytes, offset(cell.classes, road.into(), cell.class_width.into())?, cell.class_width)?;
        if class >= self.classes {
            return Err(invalid("a bad cost class"));
        }
        Ok(class)
    }

    /// The snap bit of road `road` of `cell` for profile `profile`.
    pub fn allowed(&self, cell: &GroupCell, profile: u32, road: u32) -> Result<bool> {
        if profile >= self.profiles || road >= cell.roads {
            return Err(invalid("a road or a profile outside the part"));
        }
        let at = cell.allowed(profile as usize)? + u64::from(road / 8);
        Ok(byte(self.bytes, at)? >> (road % 8) & 1 != 0)
    }

    /// The cost basis of class `class` for profile `profile`; `None` where the profile excludes
    /// the road.
    pub fn basis(&self, class: u32, profile: u32) -> Result<Option<CostBasis>> {
        if class >= self.classes || profile >= self.profiles {
            return Err(invalid("a class outside the table"));
        }
        let index = u64::from(class) * u64::from(self.profiles) + u64::from(profile);
        let at = offset(self.classes_at.into(), index, CLASS_ENTRY as u64)?;
        let word = |k: u64| -> Result<u64> {
            Ok(u64::from(u32_at(self.bytes, at + 8 * k)?) | u64::from(u32_at(self.bytes, at + 8 * k + 4)?) << 32)
        };
        let basis =
            CostBasis { factor: f64::from_bits(word(0)?), fall: f64::from_bits(word(1)?), ferry: word(2)? != 0 };
        if basis.factor == 0.0 {
            return Ok(None);
        }
        if !basis.valid() || word(2)? > 1 {
            return Err(invalid("a bad cost basis"));
        }
        Ok(Some(basis))
    }

    /// Slot `index` of profile `profile`: the offset and the size of a cost table.
    pub fn slot(&self, profile: u32, index: u32) -> Result<(u32, u32)> {
        let per_profile = u64::from(self.cells) + u64::from(self.upper);
        if profile >= self.profiles || u64::from(index) >= per_profile {
            return Err(invalid("a slot outside the part"));
        }
        let at = offset(self.slots_at.into(), u64::from(profile) * per_profile + u64::from(index), 8)?;
        Ok((u32_at(self.bytes, at)?, u32_at(self.bytes, at + 4)?))
    }

    /// The cost table of slot `index` of profile `profile`, of a cell with `rows` entering and
    /// `columns` leaving roads; `None` for a slot of 0 bytes.
    pub fn table(&self, profile: u32, index: u32, rows: u32, columns: u32) -> Result<Option<Table<'a>>> {
        let (at, bytes) = self.slot(profile, index)?;
        if bytes == 0 {
            return Ok(None);
        }
        Table::parse(slice(self.bytes, at.into(), bytes.into())?, rows, columns).map(Some)
    }
}

/// The bytes of the header of a cost table.
pub const TABLE_HEADER: usize = 16;
/// The largest finite value of a cost table.
pub const TABLE_MAX: u64 = u32::MAX as u64 - 1;

/// The cost table of one cell and profile (rule T1 of `specs/route-package.md`). The value at
/// (row, column) is the least cost of a path from the entering road of the row to the leaving road
/// of the column whose roads between the two arrive in the cell. It holds the cost of each turn of
/// the path and the full total cost of each road after the entering road, the leaving road
/// included, and not the cost of the entering road. A road between two child cells counts once:
/// the table of the first child holds it as a leaving road, the row of the next child starts after
/// it. `u64::MAX` (all ones in the bytes) means that no such path exists.
#[derive(Clone, Copy, Debug)]
pub struct Table<'a> {
    bytes: &'a [u8],
    pub rows: u32,
    pub columns: u32,
    pub width: u8,
    /// 0: the values by row; 1: by row, then by column.
    pub layout: u8,
}

impl<'a> Table<'a> {
    /// Checks the header against `rows` and `columns`, and the size of the values.
    pub fn parse(bytes: &'a [u8], rows: u32, columns: u32) -> Result<Self> {
        if bytes.len() < TABLE_HEADER || u32_at(bytes, 0)? != rows || u32_at(bytes, 4)? != columns {
            return Err(invalid("a cost table of another size"));
        }
        let (width, layout) = (bytes[8], bytes[9]);
        if ![1, 2, 4].contains(&width) || layout > 1 || bytes[10..TABLE_HEADER] != [0; 6] {
            return Err(invalid("a bad cost table header"));
        }
        let values = offset(0, rows.into(), columns.into())?;
        if offset(TABLE_HEADER as u64, values, u64::from(width) * (1 + u64::from(layout)))? != bytes.len() as u64 {
            return Err(invalid("a cost table of another size"));
        }
        Ok(Self { bytes, rows, columns, width, layout })
    }

    /// `count` values from value `start`, each `step` after the one before, of the values by row and
    /// the copy by column after them.
    fn values(&self, start: usize, step: usize, count: u32) -> impl Iterator<Item = u64> + 'a {
        let column = Column { bytes: &self.bytes[TABLE_HEADER..], width: self.width };
        (0..count as usize).map(move |k| match column.finite((start + k * step) as u32) {
            Ok(Some(value)) => value.into(),
            _ => u64::MAX,
        })
    }

    /// The value at (`row`, `column`); `u64::MAX` for no path. Panics outside the table.
    pub fn get(&self, row: u32, column: u32) -> u64 {
        assert!(row < self.rows && column < self.columns, "a place outside the cost table");
        self.values(row as usize * self.columns as usize + column as usize, 1, 1).next().unwrap_or(u64::MAX)
    }

    pub fn row(&self, row: u32) -> impl Iterator<Item = u64> + 'a {
        assert!(row < self.rows, "a row outside the cost table");
        self.values(row as usize * self.columns as usize, 1, self.columns)
    }

    /// The values of `column`, from the copy by column when the table has one.
    pub fn column(&self, column: u32) -> impl Iterator<Item = u64> + 'a {
        assert!(column < self.columns, "a column outside the cost table");
        let (rows, columns, column) = (self.rows as usize, self.columns as usize, column as usize);
        match self.layout {
            1 => self.values(rows * columns + column * rows, 1, self.rows),
            _ => self.values(column, columns, self.rows),
        }
    }
}

/// Appends the cost table of `values`, by row with `u64::MAX` for no path. It takes the narrowest
/// width, and adds the copy by column when the values by row take more than `columns_from` bytes
/// and the table has more than one row and column. Returns the first value above `TABLE_MAX`.
pub fn encode_table(
    rows: u32,
    columns: u32,
    values: &[u64],
    columns_from: usize,
    out: &mut Vec<u8>,
) -> std::result::Result<(), u64> {
    assert_eq!(values.len(), rows as usize * columns as usize, "the values of a cost table");
    let finite = values.iter().copied().filter(|&value| value != u64::MAX);
    if let Some(value) = finite.clone().find(|&value| value > TABLE_MAX) {
        return Err(value);
    }
    let width = width(finite.max().map(|value| value as u32));
    let layout = u8::from(values.len() * usize::from(width) > columns_from && rows > 1 && columns > 1);
    out.extend(rows.to_le_bytes());
    out.extend(columns.to_le_bytes());
    out.extend([width, layout, 0, 0, 0, 0, 0, 0]);
    let put = |out: &mut Vec<u8>, value: u64| {
        let value = if value == u64::MAX { all_ones(width) } else { value as u32 };
        out.extend(&value.to_le_bytes()[..usize::from(width)]);
    };
    values.iter().for_each(|&value| put(out, value));
    if layout == 1 {
        for column in 0..columns as usize {
            (0..rows as usize).for_each(|row| put(out, values[row * columns as usize + column]));
        }
    }
    Ok(())
}

/// The class entry of one profile: 24 bytes, all zero where the profile excludes the road.
pub fn class_entry(basis: Option<CostBasis>) -> [u8; CLASS_ENTRY] {
    let mut entry = [0; CLASS_ENTRY];
    if let Some(basis) = basis {
        entry[..8].copy_from_slice(&basis.factor.to_bits().to_le_bytes());
        entry[8..16].copy_from_slice(&basis.fall.to_bits().to_le_bytes());
        entry[16..].copy_from_slice(&u64::from(basis.ferry).to_le_bytes());
    }
    entry
}

/// A level-1 record of the geometry part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GeometryCell {
    /// West, south, east, north of the shapes of its roads that are not long.
    pub bounds: [i32; 4],
    pub roads: u32,
    pub block: u32,
    /// The size of the records of the block.
    pub bytes: u32,
    pub offset_width: u8,
}

impl GeometryCell {
    pub fn encode(&self, out: &mut Vec<u8>) {
        for value in self.bounds {
            out.extend(value.to_le_bytes());
        }
        for value in [self.roads, self.block, self.bytes] {
            out.extend(value.to_le_bytes());
        }
        out.extend([self.offset_width, 0, 0, 0]);
    }

    /// The offset width of a block with `bytes` of records.
    pub fn offset_width(bytes: usize) -> u8 {
        if bytes < 0xFFFF {
            2
        } else {
            4
        }
    }

    /// The offset of the first record in the part.
    fn records(&self) -> Result<u64> {
        offset(self.block.into(), u64::from(self.roads) + 1, self.offset_width.into())
    }
}

/// The geometry part of a download cell.
#[derive(Clone, Copy, Debug)]
pub struct Geometry<'a> {
    bytes: &'a [u8],
    pub cells: u32,
    pub long: u32,
    long_at: u32,
    pub sets: u32,
    sets_at: u32,
}

impl<'a> Geometry<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Self> {
        let field = |k: u64| u32_at(bytes, 4 * k);
        let view =
            Self { bytes, cells: field(0)?, long: field(1)?, long_at: field(2)?, sets: field(3)?, sets_at: field(4)? };
        within(bytes, PART_HEADER as u64, view.cells.into(), GEOMETRY_RECORD as u64)?;
        within(bytes, view.long_at.into(), view.long.into(), LONG_RECORD as u64)?;
        within(bytes, view.sets_at.into(), u64::from(view.sets) + 1, 4)?;
        Ok(view)
    }

    pub fn level1(&self, index: u32) -> Result<GeometryCell> {
        if index >= self.cells {
            return Err(invalid("a level-1 cell outside the part"));
        }
        let at = offset(PART_HEADER as u64, index.into(), GEOMETRY_RECORD as u64)?;
        let cell = GeometryCell {
            bounds: bounds_at(self.bytes, at)?,
            roads: u32_at(self.bytes, at + 16)?,
            block: u32_at(self.bytes, at + 20)?,
            bytes: u32_at(self.bytes, at + 24)?,
            offset_width: byte(self.bytes, at + 28)?,
        };
        if ![2, 4].contains(&cell.offset_width) {
            return Err(invalid("a bad offset width"));
        }
        within(self.bytes, cell.records()?, 1, cell.bytes.into())?;
        Ok(cell)
    }

    /// The record of road `index` of `cell`.
    fn record(&self, cell: &GeometryCell, index: u32) -> Result<&'a [u8]> {
        if index >= cell.roads {
            return Err(invalid("a road outside its cell"));
        }
        let width = cell.offset_width;
        let at = offset(cell.block.into(), index.into(), width.into())?;
        let (start, end) = (int(self.bytes, at, width)?, int(self.bytes, at + u64::from(width), width)?);
        if start > end || end > cell.bytes {
            return Err(invalid("a bad record offset"));
        }
        slice(self.bytes, cell.records()? + u64::from(start), u64::from(end - start))
    }

    /// Fills `road` with road `index` of `cell`. Returns its closure field, as `closure` does.
    pub fn road(&self, cell: &GeometryCell, index: u32, road: &mut Road) -> Result<u32> {
        self.checked(decode_road(self.record(cell, index)?, cell.bounds, road)?)
    }

    /// The closure field of road `index` of `cell`, without its shape: 0, or 1 plus the index of its
    /// closure set.
    pub fn closure(&self, cell: &GeometryCell, index: u32) -> Result<u32> {
        self.checked(decode_head(self.record(cell, index)?)?.1)
    }

    fn checked(&self, closure: u32) -> Result<u32> {
        (closure <= self.sets).then_some(closure).ok_or_else(|| invalid("a closure set outside the table"))
    }

    /// Entry `k` of the long list: the road as an index in the download cell, and its box.
    pub fn long(&self, k: u32) -> Result<(u32, [i32; 4])> {
        if k >= self.long {
            return Err(invalid("a long road outside the list"));
        }
        let at = offset(self.long_at.into(), k.into(), LONG_RECORD as u64)?;
        Ok((u32_at(self.bytes, at)?, bounds_at(self.bytes, at + 4)?))
    }

    /// Closure set `k`.
    pub fn set(&self, k: u32) -> Result<Set> {
        if k >= self.sets {
            return Err(invalid("a closure set outside the table"));
        }
        let first = offset(self.sets_at.into(), u64::from(self.sets) + 1, 4)?;
        let entry = offset(self.sets_at.into(), k.into(), 4)?;
        let (start, end) = (u32_at(self.bytes, entry)?, u32_at(self.bytes, entry + 4)?);
        if start > end {
            return Err(invalid("a bad closure set offset"));
        }
        decode_set(slice(self.bytes, first + u64::from(start), u64::from(end - start))?)
    }
}

pub fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn put_signed(out: &mut Vec<u8>, value: i64) {
    put_varint(out, (value << 1 ^ value >> 63) as u64);
}

#[inline]
fn varint(bytes: &[u8], at: &mut usize) -> Result<u64> {
    // Most values of a shape take one byte.
    match bytes.get(*at) {
        Some(&byte) if byte < 0x80 => {
            *at += 1;
            Ok(byte.into())
        }
        _ => long_varint(bytes, at),
    }
}

fn long_varint(bytes: &[u8], at: &mut usize) -> Result<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = get(bytes, *at)?;
        *at += 1;
        value |= u64::from(byte & 0x7F) << shift;
        if byte < 0x80 {
            return Ok(value);
        }
    }
    Err(invalid("a varint above 64 bits"))
}

#[inline]
fn signed(bytes: &[u8], at: &mut usize) -> Result<i64> {
    let value = varint(bytes, at)?;
    Ok((value >> 1) as i64 ^ -((value & 1) as i64))
}

fn get(bytes: &[u8], at: usize) -> Result<u8> {
    bytes.get(at).copied().ok_or_else(|| invalid("a short record"))
}

fn small(value: u64) -> Result<u32> {
    u32::try_from(value).map_err(|_| invalid("a value above 32 bits"))
}

/// Appends the geometry record of `road` to `out`. `closure` is 0, or 1 plus the index of its
/// closure set; `bounds` is the box of its level-1 cell.
pub fn encode_road(road: &Road, closure: u32, bounds: [i32; 4], out: &mut Vec<u8>) -> std::result::Result<(), String> {
    let way = u64::try_from(road.way).map_err(|_| format!("way {} has a negative ID", road.way))?;
    let mtb = match road.difficulty {
        255 => 15,
        scale @ 0..=6 => scale,
        scale => return Err(format!("way {}: MTB scale {scale} does not fit the record", road.way)),
    };
    let sac = match road.hiking_difficulty {
        None => 15,
        Some(255) => 14,
        Some(scale @ 0..=6) => scale,
        Some(scale) => return Err(format!("way {}: SAC scale {scale} does not fit the record", road.way)),
    };
    if road.access > 7 || road.shape.len() < 2 {
        return Err(format!("way {}: bad access or fewer than two points", road.way));
    }
    put_varint(out, way);
    out.push(road.surface as u8 | road.access << 3);
    out.push(mtb | sac << 4);
    put_varint(out, road.length_m.into());
    put_varint(out, closure.into());
    put_varint(out, road.shape.len() as u64);
    let (mut previous, mut step) = ([i64::from(bounds[1]), i64::from(bounds[0])], [0i64; 2]);
    for (k, point) in road.shape.iter().enumerate() {
        let here = [i64::from(point.lat), i64::from(point.lon)];
        for axis in 0..2 {
            let delta = here[axis] - previous[axis];
            put_signed(out, if k < 2 { delta } else { delta - step[axis] });
            step[axis] = delta;
        }
        previous = here;
    }
    let mut bits = 0u32;
    for point in &road.shape {
        put_varint(out, (point.elevation.to_bits() ^ bits).into());
        bits = point.elevation.to_bits();
    }
    Ok(())
}

/// The fields of the geometry record `bytes` before its points: a road without a shape, its closure
/// field, and the offset of the point count.
fn decode_head(bytes: &[u8]) -> Result<(Road, u32, usize)> {
    let mut at = 0;
    let way = i64::try_from(varint(bytes, &mut at)?).map_err(|_| invalid("a way ID above 63 bits"))?;
    let (use_, scales) = (get(bytes, at)?, get(bytes, at + 1)?);
    at += 2;
    let surface =
        [Surface::Unknown, Surface::Paved, Surface::Compacted, Surface::Gravel, Surface::Dirt, Surface::Rough]
            .get(usize::from(use_ & 7))
            .copied()
            .ok_or_else(|| invalid("a bad surface"))?;
    let difficulty = match scales & 15 {
        15 => 255,
        scale @ 0..=6 => scale,
        _ => return Err(invalid("a bad MTB scale")),
    };
    let hiking_difficulty = match scales >> 4 {
        15 => None,
        14 => Some(255),
        scale @ 0..=6 => Some(scale),
        _ => return Err(invalid("a bad SAC scale")),
    };
    let length_m = small(varint(bytes, &mut at)?)?;
    let closure = small(varint(bytes, &mut at)?)?;
    let access = use_ >> 3 & 7;
    Ok((Road { way, length_m, surface, access, difficulty, hiking_difficulty, ..Road::default() }, closure, at))
}

/// Fills `road` from its geometry record `bytes`, with the box `bounds` of its level-1 cell. The
/// fields that the record does not have get their default. Returns the closure field.
pub fn decode_road(bytes: &[u8], bounds: [i32; 4], road: &mut Road) -> Result<u32> {
    let (head, closure, mut at) = decode_head(bytes)?;
    let points = varint(bytes, &mut at)?;
    // Each point takes at least three bytes, so the count is bounded by the record.
    if points < 2 || points > bytes.len() as u64 {
        return Err(invalid("a bad point count"));
    }
    let mut shape = std::mem::take(&mut road.shape);
    shape.clear();
    let (mut previous, mut step) = ([i64::from(bounds[1]), i64::from(bounds[0])], [0i64; 2]);
    for k in 0..points {
        let mut here = [0; 2];
        for axis in 0..2 {
            let value = signed(bytes, &mut at)?;
            let delta = if k < 2 { Some(value) } else { value.checked_add(step[axis]) };
            let delta = delta.ok_or_else(|| invalid("a point outside 64 bits"))?;
            here[axis] = previous[axis].checked_add(delta).ok_or_else(|| invalid("a point outside 64 bits"))?;
            step[axis] = delta;
        }
        let [Ok(lat), Ok(lon)] = here.map(i32::try_from) else { return Err(invalid("a point outside 32 bits")) };
        shape.push(Point { lat, lon, elevation: 0.0 });
        previous = here;
    }
    let mut bits = 0u32;
    for point in &mut shape {
        bits ^= small(varint(bytes, &mut at)?)?;
        point.elevation = f32::from_bits(bits);
    }
    if at != bytes.len() {
        return Err(invalid("trailing bytes in a road record"));
    }
    *road = Road { shape, ..head };
    Ok(closure)
}

/// Appends closure set `set`: a count and its entries.
pub fn encode_set(set: &[(u8, Closure)], out: &mut Vec<u8>) -> std::result::Result<(), String> {
    out.push(u8::try_from(set.len()).map_err(|_| "a closure set has more than 255 entries")?);
    for (modes, closure) in set {
        out.push(*modes);
        out.push(closure.kind as u8);
        put_varint(out, closure.condition.len() as u64);
        out.extend(closure.condition.as_bytes());
    }
    Ok(())
}

pub fn decode_set(bytes: &[u8]) -> Result<Set> {
    let count = get(bytes, 0)?;
    let mut at = 1;
    let mut set = Vec::with_capacity(count.into());
    for _ in 0..count {
        let (modes, kind) = (get(bytes, at)?, get(bytes, at + 1)?);
        at += 2;
        let kind = *Kind::ALL.get(usize::from(kind)).ok_or_else(|| invalid("a bad closure kind"))?;
        let length =
            usize::try_from(varint(bytes, &mut at)?).map_err(|_| invalid("a closure condition above the target"))?;
        let text = bytes.get(at..at.saturating_add(length)).ok_or_else(|| invalid("a short closure condition"))?;
        let condition = std::str::from_utf8(text).map_err(|_| invalid("a closure condition that is not UTF-8"))?.into();
        at += length;
        set.push((modes, Closure { kind, condition }));
    }
    if at != bytes.len() {
        return Err(invalid("trailing bytes in a closure set"));
    }
    Ok(set)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NO_ELEVATION;

    #[test]
    fn a_closure_set_gives_back_each_kind() {
        let set: Set = (1u8..)
            .zip(Kind::ALL)
            .map(|(modes, kind)| (modes, Closure { kind, condition: format!("{kind:?}") }))
            .collect();
        let mut bytes = Vec::new();
        encode_set(&set, &mut bytes).unwrap();
        assert_eq!(decode_set(&bytes).unwrap(), set);
        // The last kind of the enum is the last of the list.
        assert_eq!(Kind::Reported as usize, Kind::ALL.len() - 1);
    }

    #[test]
    fn a_road_record_gives_back_each_field_and_bit() {
        let point = |lat, lon, elevation| Point { lat, lon, elevation };
        let road = Road {
            way: 1 << 40,
            length_m: 12_345,
            surface: Surface::Rough,
            access: 5,
            difficulty: 255,
            hiking_difficulty: Some(255),
            shape: vec![
                point(47_000_000, 8_000_000, NO_ELEVATION),
                point(46_999_990, 8_000_015, 412.25),
                point(47_000_100, 7_999_000, -0.0),
            ],
            ..Road::default()
        };
        let bounds = [7_999_000, 46_999_000, 8_100_000, 47_100_000];
        let mut bytes = Vec::new();
        encode_road(&road, 3, bounds, &mut bytes).unwrap();
        let mut decoded = Road { class: 4, structure: true, ..Road::default() };
        assert_eq!(decode_road(&bytes, bounds, &mut decoded).unwrap(), 3);
        let bits = |road: &Road| road.shape.iter().map(|p| (p.lat, p.lon, p.elevation.to_bits())).collect::<Vec<_>>();
        assert_eq!(bits(&decoded), bits(&road));
        assert_eq!((decoded.class, decoded.structure, decoded.hiking_difficulty), (0, false, Some(255)));
        assert!(decode_road(&bytes[..bytes.len() - 1], bounds, &mut decoded).is_err());
        assert!(encode_road(&Road { difficulty: 7, ..road }, 0, bounds, &mut bytes).is_err());
    }

    #[test]
    fn a_view_of_short_or_overflowing_bytes_gives_an_error() {
        let fields = |values: &[u32]| values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        for len in 0..PART_HEADER {
            let bytes = vec![0; len];
            assert!(Topology::new(&bytes).is_err() && Group::new(&bytes).is_err() && Geometry::new(&bytes).is_err());
        }
        assert!(Directory::new(&[0; HEADER - 1]).is_err());
        // Column sizes above 32 bits.
        let mut topology = fields(&[1, 0, 0, 0, 52, 0]);
        let cell = Level1 {
            roads: 0x4000_0000,
            turns: u32::MAX,
            block: 52,
            first_width: 4,
            head_width: 4,
            ..Level1::default()
        };
        cell.encode(&mut topology);
        assert!(Topology::new(&topology).unwrap().level1(0).is_err());
        let mut geometry = fields(&[1, 0, 56, 0, 52, 0]);
        GeometryCell { roads: u32::MAX, block: 60, bytes: u32::MAX, offset_width: 4, ..GeometryCell::default() }
            .encode(&mut geometry);
        geometry.extend([0; 4]);
        assert!(Geometry::new(&geometry).unwrap().level1(0).is_err());
        // One profile, so the count of the slots overflows only at `cells + upper`.
        let mut group = fields(&[1, u32::MAX, 1, 0, 0, 24]);
        group.extend([0; 8]);
        assert!(Group::new(&group).is_err());
        let mut table = fields(&[u32::MAX, u32::MAX]);
        table.extend([4, 1, 0, 0, 0, 0, 0, 0]);
        assert!(Table::parse(&table[..TABLE_HEADER - 1], u32::MAX, u32::MAX).is_err());
        assert!(Table::parse(&table, u32::MAX, u32::MAX).is_err());
        // A position that passes 64 bits: way 1, no scales, 1 m, no closure, 2 points.
        let mut record = vec![1, 0, 0xFF, 1, 0, 2];
        put_varint(&mut record, u64::MAX - 1);
        record.extend([0, 0, 0, 0, 0]);
        assert!(decode_road(&record, [0, 1, 0, 1], &mut Road::default()).is_err());
    }
}
