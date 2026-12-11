//! One replaceable row per feature tile. The store's collection may discard the entire database.

use std::path::Path;
use std::sync::Mutex;

use obc_data::store::sha256_hex;
use rusqlite::{params, Connection};

/// A larger result goes straight to the archive.
const LIMIT: usize = 4 << 20;

pub(super) struct Cache(Mutex<Connection>);

impl Cache {
    pub fn open(dir: &Path) -> Option<Self> {
        std::fs::create_dir_all(dir).ok()?;
        let db = Connection::open(dir.join("stamps.sqlite")).ok()?;
        // Cap the cache at 4 GiB. Busy, full, absent and damaged caches are all misses.
        db.execute_batch(
            "PRAGMA page_size=4096;
             PRAGMA max_page_count=1048576;
             PRAGMA busy_timeout=50;
             PRAGMA synchronous=OFF;
             CREATE TABLE IF NOT EXISTS tiles(id INTEGER PRIMARY KEY, input TEXT, digest TEXT, nodes BLOB);",
        )
        .ok()?;
        Some(Self(Mutex::new(db)))
    }

    pub fn get(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        let (digest, bytes): (String, Vec<u8>) = self
            .0
            .lock()
            .ok()?
            .query_row(
                "SELECT digest, nodes FROM tiles WHERE id=? AND input=? AND length(nodes)<=? AND length(digest)=64",
                params![id as i64, key, LIMIT as i64],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .ok()?;
        (digest == checksum(key, &bytes)).then_some(bytes)
    }

    pub fn put(&self, id: u64, key: &str, nodes: &[u8]) {
        let digest = checksum(key, nodes);
        if let Ok(db) = self.0.lock() {
            let _ =
                db.execute("INSERT OR REPLACE INTO tiles VALUES (?, ?, ?, ?)", params![id as i64, key, digest, nodes]);
        }
    }
}

/// The worker receives only the feature tile's coordinates and body. Bounds and attribution
/// belong to the archive, and cannot change the nodes. Bind the checksum to the entire input.
pub(super) fn key(version: &str, sources: &str, id: u64, body: &[u8]) -> String {
    format!("{version}:{sources}:{id}:{}", sha256_hex(body))
}

fn checksum(key: &str, bytes: &[u8]) -> String {
    sha256_hex(format!("{key}:{}", sha256_hex(bytes)).as_bytes())
}

pub(super) fn append(block: &mut Option<Vec<u8>>, id: u64, data: &[u8]) {
    let Some(bytes) = block else { return };
    if bytes.len() + 12 + data.len() > LIMIT {
        *block = None;
        return;
    }
    bytes.extend(id.to_le_bytes());
    bytes.extend((data.len() as u32).to_le_bytes());
    bytes.extend(data);
}

pub(super) fn nodes(mut bytes: &[u8]) -> Option<Vec<(u64, &[u8])>> {
    let mut nodes = Vec::new();
    while !bytes.is_empty() {
        // A z13 mask and its sixteen owner nodes are the largest group.
        if nodes.len() == 17 {
            return None;
        }
        let (head, rest) = bytes.split_at_checked(12)?;
        let id = u64::from_le_bytes(head[..8].try_into().ok()?);
        let size = u32::from_le_bytes(head[8..].try_into().ok()?);
        let (data, next) = rest.split_at_checked(size as usize)?;
        nodes.push((id, data));
        bytes = next;
    }
    (!nodes.is_empty()).then_some(nodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_complete_matching_block_is_reused() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::open(dir.path()).unwrap();
        let mut block = Some(Vec::new());
        append(&mut block, 8, b"owner");
        append(&mut block, 2, b"mask");
        let bytes = block.unwrap();
        let wanted = key("one", "worker", 2, b"features");
        cache.put(2, &wanted, &bytes);
        let hit = cache.get(2, &wanted).unwrap();
        assert_eq!(nodes(&hit).unwrap(), [(8, &b"owner"[..]), (2, &b"mask"[..])]);
        for miss in [
            key("two", "worker", 2, b"features"),
            key("one", "other", 2, b"features"),
            key("one", "worker", 3, b"features"),
            key("one", "worker", 2, b"changed"),
        ] {
            assert!(cache.get(2, &miss).is_none());
        }
        cache.0.lock().unwrap().execute("UPDATE tiles SET nodes=zeroblob(length(nodes))", []).unwrap();
        assert!(cache.get(2, &wanted).is_none());
        assert!(nodes(&hit[..hit.len() - 1]).is_none());
        let mut large = Some(Vec::new());
        append(&mut large, 0, &vec![0; LIMIT]);
        assert!(large.is_none());
    }
}
