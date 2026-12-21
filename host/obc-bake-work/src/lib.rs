//! File-backed columns and external sort for the planner bakers.

pub mod sort;
pub mod work;

use memmap2::{Mmap, MmapMut};
use std::fs;
use std::marker::PhantomData;
use std::path::Path;

/// The smallest file of a column, and its smallest growth step.
const FIRST_BYTES: usize = 1 << 16;

/// Invariant: the first `len` slots of the mapping hold values that `extend` wrote, and nothing
/// else maps or writes the file.
pub struct Column<T> {
    len: usize,
    /// None until the column takes its first value.
    file: Option<Mapped>,
    values: PhantomData<T>,
}

enum Mapped {
    Work {
        /// Dropped before `file` removes the file: Windows cannot remove or resize a mapped file.
        map: MmapMut,
        file: work::File,
    },
    /// A stored file, read-only: `push` and `values_mut` panic.
    Stored(Mmap),
}

impl<T> Default for Column<T> {
    fn default() -> Self {
        Self { len: 0, file: None, values: PhantomData }
    }
}

impl<T: Copy> Column<T> {
    pub fn filled(len: usize, value: T) -> Self {
        std::iter::repeat_n(value, len).collect()
    }

    pub fn push(&mut self, value: T) {
        self.extend(&[value]);
    }

    pub fn extend(&mut self, values: &[T]) {
        if values.is_empty() {
            return;
        }
        self.reserve(values.len());
        let Some(Mapped::Work { map, .. }) = &mut self.file else { unreachable!("reserve maps a work file") };
        // SAFETY: `reserve` made room for `values` after the first `len` slots, and a mapping is
        // page-aligned, so every slot is aligned for `T`.
        unsafe {
            let end = map.as_mut_ptr().cast::<T>().add(self.len);
            std::ptr::copy_nonoverlapping(values.as_ptr(), end, values.len());
        }
        self.len += values.len();
    }

    pub fn pop(&mut self) -> Option<T> {
        let value = *self.values().last()?;
        self.len -= 1;
        Some(value)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn values(&self) -> &[T] {
        let start = match &self.file {
            None => return &[],
            Some(Mapped::Work { map, .. }) => map.as_ptr(),
            Some(Mapped::Stored(map)) => map.as_ptr(),
        };
        // SAFETY: see the invariant of `Column`; `open` checks the size of a stored file.
        unsafe { std::slice::from_raw_parts(start.cast(), self.len) }
    }

    pub fn values_mut(&mut self) -> &mut [T] {
        match &mut self.file {
            None => &mut [],
            // SAFETY: see the invariant of `Column`.
            Some(Mapped::Work { map, .. }) => unsafe {
                std::slice::from_raw_parts_mut(map.as_mut_ptr().cast(), self.len)
            },
            Some(Mapped::Stored(_)) => panic!("a stored column is read-only"),
        }
    }

    /// Appends value `order[i]` of `source` for each `i`.
    pub fn extend_permuted(&mut self, source: &Self, order: &[u32]) {
        self.reserve(order.len());
        let values = source.values();
        for &i in order {
            self.push(values[i as usize]);
        }
    }

    fn capacity(&self) -> usize {
        match &self.file {
            None => 0,
            Some(Mapped::Work { map, .. }) => map.len() / size_of::<T>(),
            Some(Mapped::Stored(_)) => self.len,
        }
    }

    /// Grows the file until it holds `additional` more values. A remap copies no data, so a step
    /// of 1/8 of the file keeps growth amortized O(1), and a column takes at most about 1/8 more
    /// disk than its values.
    pub fn reserve(&mut self, additional: usize) {
        let needed = self.len.checked_add(additional).expect("column length overflow");
        if needed <= self.capacity() {
            return;
        }
        // If remapping fails, a caller that catches the panic must see an empty column.
        let len = std::mem::take(&mut self.len);
        let (file, old) = match self.file.take() {
            Some(Mapped::Work { map, file }) => (file, map.len()),
            Some(Mapped::Stored(_)) => panic!("a stored column is read-only"),
            None => (work::File::create().unwrap_or_else(|e| panic!("create a work file: {e}")), 0),
        };
        let bytes = needed
            .checked_mul(size_of::<T>())
            .expect("column size overflow")
            .max(old.saturating_add((old / 8).max(FIRST_BYTES)));
        assert!(bytes <= isize::MAX as usize && size_of::<T>() != 0, "invalid column size");
        let map =
            map(&file, old, bytes).unwrap_or_else(|e| panic!("grow the work file {}: {e}", file.path().display()));
        assert!(map.as_ptr().cast::<T>().is_aligned());
        self.file = Some(Mapped::Work { map, file });
        self.len = len;
    }

    /// Moves the values into the file `path`: a rename of the work file, cut to its values, or a
    /// copy where the rename fails, such as across file systems.
    pub fn save(mut self, path: &Path) -> std::io::Result<()> {
        let bytes = self.len * size_of::<T>();
        match self.file.take() {
            Some(Mapped::Work { map, file }) => {
                drop(map);
                fs::OpenOptions::new().write(true).open(file.path())?.set_len(bytes as u64)?;
                if fs::rename(file.path(), path).is_err() {
                    fs::copy(file.path(), path)?;
                }
                Ok(())
            }
            Some(Mapped::Stored(map)) => fs::write(path, &map[..bytes]),
            None => fs::write(path, []),
        }
    }

    /// Maps the file `path` read-only.
    ///
    /// # Safety
    /// The file must remain immutable for the mapping's lifetime. Its contents
    /// must be a valid sequence of values of T.
    pub unsafe fn open(path: &Path) -> std::io::Result<Self> {
        let file = fs::File::open(path)?;
        let bytes = usize::try_from(file.metadata()?.len()).map_err(|_| std::io::ErrorKind::InvalidData)?;
        if size_of::<T>() == 0 || bytes > isize::MAX as usize {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        if !bytes.is_multiple_of(size_of::<T>()) {
            let message = format!("{} is not a whole number of {}", path.display(), std::any::type_name::<T>());
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, message));
        }
        if bytes == 0 {
            return Ok(Self::default());
        }
        // SAFETY: a store object is never changed in place: a new version is a new file.
        let map = unsafe { Mmap::map(&file)? };
        assert!(map.as_ptr().cast::<T>().is_aligned());
        Ok(Self { len: bytes / size_of::<T>(), file: Some(Mapped::Stored(map)), values: PhantomData })
    }
}

/// Writes zeros from byte `old` to byte `bytes`, then maps the file. A sparse file would fault on a
/// store into the mapping when the disk is full; a write gives an error instead.
fn map(file: &work::File, old: usize, bytes: usize) -> std::io::Result<MmapMut> {
    use std::io::{Read, Seek, SeekFrom};
    let mut handle = std::fs::OpenOptions::new().read(true).write(true).open(file.path())?;
    handle.seek(SeekFrom::Start(old as u64))?;
    std::io::copy(&mut std::io::repeat(0).take((bytes - old) as u64), &mut handle)?;
    // SAFETY: the file is the column's own, in the bake's own folder: no one else changes it.
    unsafe { MmapMut::map_mut(&handle) }
}

impl<T: Copy> FromIterator<T> for Column<T> {
    fn from_iter<I: IntoIterator<Item = T>>(values: I) -> Self {
        let values = values.into_iter();
        let mut column = Self::default();
        column.reserve(values.size_hint().0);
        for value in values {
            column.push(value);
        }
        column
    }
}

impl<T: Copy> Clone for Column<T> {
    fn clone(&self) -> Self {
        let mut column = Self::default();
        column.extend(self.values());
        column
    }
}

impl<T: Copy + std::fmt::Debug> std::fmt::Debug for Column<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.values()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_save_removes_the_work_file() {
        let column = Column::filled(1, 0u32);
        let Some(Mapped::Work { file, .. }) = &column.file else { panic!("a work column") };
        let path = file.path().to_owned();
        assert!(column.save(&path.join("not-a-directory")).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn a_column_reads_back_what_it_took_across_growth() {
        type Value = (u64, u32);
        let first = FIRST_BYTES / size_of::<Value>();
        let taken: Vec<Value> = (0..3 * first as u64).map(|i| (i * 7919, i as u32)).collect();
        let mut column = Column::default();
        for &value in &taken {
            column.push(value);
        }
        assert!(column.capacity() > first, "the file grew");
        assert_eq!(column.values(), taken);
        let Some(Mapped::Work { file, .. }) = &column.file else { panic!("a work column") };
        let path = file.path().to_owned();
        assert!(path.exists());
        drop(column);
        assert!(!path.exists(), "a dropped column removes its file");
    }
}
