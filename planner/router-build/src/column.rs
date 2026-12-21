//! Stored columns and layout of routing work layers.

pub use obc_bake_work::Column;
use planner_router::model::Point;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(target_endian = "big")]
compile_error!("a stored column holds little-endian values: the bake runs only on a little-endian target");

/// A value that a stored column holds: an integer, or a `#[repr(C)]` record of integers whose
/// size is the sum of its fields, so the file has no byte that the bake did not write.
/// `Point` also holds its `f32` height.
///
/// # Safety
/// Every bit pattern must be valid and there must be no padding.
pub unsafe trait Stored: Copy {
    /// The type in `layout.json`.
    const NAME: &'static str;
}

macro_rules! stored {
    ($($type:ty),*) => {
        $(
            // SAFETY: integer fields with checked record sizes.
            unsafe impl Stored for $type {
                const NAME: &'static str = stringify!($type);
            }
        )*
    };
}

stored!(
    u8,
    u16,
    u32,
    u64,
    i32,
    i64,
    [u32; 2],
    crate::source::NodeRef,
    crate::source::WayFacts,
    crate::source::Rule,
    crate::Turn
);

// SAFETY: two integers and a float, with the size checked below.
unsafe impl Stored for Point {
    const NAME: &'static str = "Point";
}

const _: () = assert!(size_of::<Point>() == 4 + 4 + 4);

/// `values` cut into consecutive parts of `lengths`.
pub fn split_mut<T>(mut values: &mut [T], lengths: impl IntoIterator<Item = usize>) -> Vec<&mut [T]> {
    let parts = lengths.into_iter().map(|length| {
        let (part, rest) = std::mem::take(&mut values).split_at_mut(length);
        values = rest;
        part
    });
    parts.collect()
}

/// Many variable-length lists in one column.
#[derive(Clone, Debug)]
pub struct Lists<T: Copy> {
    ends: Column<u64>,
    values: Column<T>,
}

impl<T: Copy> Default for Lists<T> {
    fn default() -> Self {
        Self { ends: Column::default(), values: Column::default() }
    }
}

impl<T: Copy> Lists<T> {
    pub fn push(&mut self, list: &[T]) {
        self.values.extend(list);
        self.ends.push(self.values.values().len() as u64);
    }

    /// Appends a list of `length` copies of `value`, a slot that `get_mut` fills later.
    pub fn push_filled(&mut self, length: usize, value: T) {
        self.values.reserve(length);
        for _ in 0..length {
            self.values.push(value);
        }
        self.ends.push(self.values.len() as u64);
    }

    pub fn get(&self, index: usize) -> &[T] {
        let range = self.range(index);
        &self.values.values()[range]
    }

    pub fn get_mut(&mut self, index: usize) -> &mut [T] {
        let range = self.range(index);
        &mut self.values.values_mut()[range]
    }

    /// The number of lists.
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    /// The positions of list `index` in the values of all lists.
    pub fn range(&self, index: usize) -> std::ops::Range<usize> {
        let ends = self.ends.values();
        let start = if index == 0 { 0 } else { ends[index - 1] as usize };
        start..ends[index] as usize
    }

    /// The values of all lists, list after list.
    pub fn values(&self) -> &[T] {
        self.values.values()
    }

    /// Appends list `order[i]` of `source` for each `i`.
    pub fn extend_permuted(&mut self, source: &Self, order: &[u32]) {
        for &i in order {
            self.push(source.get(i as usize));
        }
    }
}

/// The stored columns of one folder of a work layer, with the type and the count of each file:
/// `layout.json`, `{"format": 1, "files": {name: {"type", "len"}}}`. A step saves each column into
/// its folder and writes the layout last; a reader opens a file only when its type and count are
/// those of the layout. `Lists` take two files, `<name>.ends` and `<name>.values`.
pub struct Layout {
    files: BTreeMap<String, (String, u64)>,
    /// The folder that a step saves into.
    dir: Option<PathBuf>,
    /// The file of each name of a read folder: in the folder, or an object of the store.
    paths: BTreeMap<String, PathBuf>,
}

impl Layout {
    pub const FILE: &'static str = "layout.json";
    const FORMAT: u64 = 1;

    /// A layout to save into the empty folder `dir`.
    pub fn create(dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Self { files: BTreeMap::new(), dir: Some(dir.to_path_buf()), paths: BTreeMap::new() })
    }

    /// The layout of a folder whose files are at `paths`, by their names in the folder.
    pub fn read(paths: BTreeMap<String, PathBuf>) -> Result<Self, String> {
        let path = paths.get(Self::FILE).ok_or("the layer has no layout.json")?;
        let text = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let value: Value = serde_json::from_slice(&text).map_err(|e| format!("layout.json: {e}"))?;
        if value["format"].as_u64() != Some(Self::FORMAT) {
            return Err(format!("layout.json has format {}; this bake reads {}", value["format"], Self::FORMAT));
        }
        let entries = value["files"].as_object().ok_or("layout.json has no files")?;
        let mut files = BTreeMap::new();
        for (name, entry) in entries {
            let (kind, len) = (entry["type"].as_str(), entry["len"].as_u64());
            let (Some(kind), Some(len)) = (kind, len) else { return Err(format!("layout.json: bad entry {name}")) };
            files.insert(name.clone(), (kind.to_string(), len));
        }
        Ok(Self { files, dir: None, paths })
    }

    /// The path of the file `name` of a read folder, or of a folder to save into.
    pub fn path(&self, name: &str) -> Result<PathBuf, String> {
        match (&self.dir, self.paths.get(name)) {
            (Some(dir), _) => Ok(dir.join(name)),
            (None, Some(path)) => Ok(path.clone()),
            (None, None) => Err(format!("the layer has no file {name}")),
        }
    }

    /// The bytes of the file `name`.
    pub fn bytes(&self, name: &str) -> Result<Vec<u8>, String> {
        let path = self.path(name)?;
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Writes the file `name`.
    pub fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let path = self.path(name)?;
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn save<T: Stored>(&mut self, name: &str, column: Column<T>) -> Result<(), String> {
        let (path, len) = (self.path(name)?, column.len() as u64);
        column.save(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.files.insert(name.into(), (T::NAME.into(), len));
        Ok(())
    }

    pub fn save_lists<T: Stored>(&mut self, name: &str, lists: Lists<T>) -> Result<(), String> {
        self.save(&format!("{name}.ends"), lists.ends)?;
        self.save(&format!("{name}.values"), lists.values)
    }

    /// Writes `layout.json`, after the files that it lists.
    pub fn finish(self) -> Result<(), String> {
        let files: serde_json::Map<String, Value> =
            self.files.into_iter().map(|(name, (kind, len))| (name, json!({"type": kind, "len": len}))).collect();
        let bytes = serde_json::to_vec(&json!({"format": Self::FORMAT, "files": files})).expect("JSON values");
        let path = self.dir.as_ref().expect("a layout to save").join(Self::FILE);
        fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn open<T: Stored>(&self, name: &str) -> Result<Column<T>, String> {
        let (kind, len) = self.files.get(name).ok_or(format!("layout.json lists no file {name}"))?;
        if kind != T::NAME {
            return Err(format!("{name} holds {kind}, not {}", T::NAME));
        }
        let path = self.path(name)?;
        // SAFETY: Stored accepts every bit pattern. Work layers are immutable store objects.
        let column = unsafe { Column::open(&path) }.map_err(|e| format!("{name}: {e}"))?;
        if column.len() as u64 != *len {
            return Err(format!("{name} holds {} values, layout.json says {len}", column.len()));
        }
        Ok(column)
    }

    pub fn open_lists<T: Stored>(&self, name: &str) -> Result<Lists<T>, String> {
        let (ends, values) = (self.open(&format!("{name}.ends"))?, self.open(&format!("{name}.values"))?);
        if ends.values().last().copied().unwrap_or(0) != values.len() as u64 {
            return Err(format!("{name}.ends does not end at the values"));
        }
        Ok(Lists { ends, values })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_column_opens_with_its_values() {
        let dir = std::env::temp_dir().join(format!("obc-column-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let numbers: Vec<u32> = (0..100_000).map(|i| i * 7919).collect();
        let shapes: [&[Point]; 3] = [&[Point { lat: 1, lon: 2, elevation: 3.5 }], &[], &[Point::default(); 2]];
        let facts = crate::source::WayFacts { class: 3, ranks: [2, 0], ..Default::default() };
        let mut layout = Layout::create(&dir).unwrap();
        layout.save("numbers", numbers.iter().copied().collect()).unwrap();
        let mut lists = Lists::default();
        shapes.iter().for_each(|shape| lists.push(shape));
        layout.save_lists("shapes", lists).unwrap();
        layout.save("facts", Column::filled(2, facts)).unwrap();
        layout.finish().unwrap();
        let paths = fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().path());
        let paths = paths.map(|path| (path.file_name().unwrap().to_string_lossy().into_owned(), path)).collect();

        let layout = Layout::read(paths).unwrap();
        assert_eq!(layout.open::<u32>("numbers").unwrap().values(), numbers);
        let lists = layout.open_lists::<Point>("shapes").unwrap();
        assert_eq!((0..3).map(|i| lists.get(i)).collect::<Vec<_>>(), shapes);
        assert_eq!(layout.open::<crate::source::WayFacts>("facts").unwrap().values(), [facts; 2]);
        assert!(layout.open::<u64>("numbers").unwrap_err().contains("holds u32"));
        fs::remove_dir_all(&dir).unwrap();
    }
}
