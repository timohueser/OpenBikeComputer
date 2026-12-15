//! The HTTP representation of content-addressed objects that a product publishes with Brotli.

use std::fs::File;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{Bucket, Scratch, Upload};

/// Chosen by the owner: near the size of quality 11, in less time.
const QUALITY: u32 = 10;

/// The source bytes of one batch. Its encoded files wait in the temporary folder until rclone has
/// sent them, so this bounds what an upload holds there. 1 GiB is some hundreds of cells, so the
/// start of rclone costs nothing for a cell. Tests take 4 KiB, so that an upload has more than one
/// batch.
const BATCH_BYTES: u64 = if cfg!(test) { 4 << 10 } else { 1 << 30 };

impl Bucket {
    /// Upload each `(file, key)` Brotli-encoded, batch by batch: every core encodes the files of a
    /// batch, then one rclone call sends them, as [`Bucket::put_many`] does.
    pub(crate) fn put_brotli(&self, files: &[(PathBuf, String)]) -> Result<(), String> {
        let upload = Upload {
            cache_control: Some(super::s3::IMMUTABLE),
            content_type: Some("application/octet-stream"),
            content_encoding: Some("br"),
            immutable: false,
        };
        let mut sent = 0;
        while sent < files.len() {
            let batch = &files[sent..][..batch(&files[sent..])?];
            eprintln!("obc data: encoding {} cell objects, after {sent} of {}", batch.len(), files.len());
            let scratch = Scratch::new()?;
            self.put_many(&encode(batch, &scratch.0)?, &upload)?;
            sent += batch.len();
        }
        Ok(())
    }
}

/// How many files at the start of `files` make one batch: at least one.
fn batch(files: &[(PathBuf, String)]) -> Result<usize, String> {
    let mut bytes = 0;
    for (count, (file, _)) in files.iter().enumerate() {
        if bytes >= BATCH_BYTES {
            return Ok(count);
        }
        bytes += std::fs::metadata(file).map_err(|e| format!("{}: {e}", file.display()))?.len();
    }
    Ok(files.len())
}

/// Encode each file of `batch` into `dir`, on every core, and give each encoded file with its key.
fn encode(batch: &[(PathBuf, String)], dir: &Path) -> Result<Vec<(PathBuf, String)>, String> {
    let encoded = |at: usize| dir.join(at.to_string());
    let next = AtomicUsize::new(0);
    let work = || loop {
        let at = next.fetch_add(1, Ordering::Relaxed);
        let Some((file, _)) = batch.get(at) else { return Ok(()) };
        if crate::engine::runs::signalled() {
            return Err("cell upload stopped".to_string());
        }
        let encode = || -> io::Result<u64> {
            let source = BufReader::new(File::open(file)?);
            let mut reader = ::brotli::CompressorReader::new(source, 64 * 1024, QUALITY, 22);
            io::copy(&mut reader, &mut File::create(encoded(at))?)
        };
        encode().map_err(|e| format!("{}: {e}", file.display()))?;
    };
    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get());
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..cores.min(batch.len())).map(|_| scope.spawn(work)).collect();
        workers.into_iter().try_for_each(|worker| worker.join().expect("an encoder does not panic"))
    })?;
    Ok(batch.iter().enumerate().map(|(at, (_, key))| (encoded(at), key.clone())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::io::Read;

    #[test]
    fn cells_upload_encoded_in_batches_and_a_check_of_the_bucket_takes_them_at_any_stored_length() {
        let scratch = Scratch::new().unwrap();
        let root = scratch.0.join("bucket");
        let bucket = Bucket::local(&root);
        let cell = |name: &str| {
            let raw = name.as_bytes().repeat(1024);
            let file = scratch.0.join(name);
            std::fs::write(&file, &raw).unwrap();
            (file, format!("objects/{}", crate::store::sha256_hex(&raw)), raw)
        };
        let cells = ["map", "terrain", "landmarks"].map(cell);
        let files: Vec<(PathBuf, String)> = cells.iter().map(|(file, key, _)| (file.clone(), key.clone())).collect();
        assert_eq!(batch(&files).unwrap(), 2, "a batch ends at the file that fills it");
        let sizes: Vec<(String, u64)> = cells.iter().map(|(_, key, raw)| (key.clone(), raw.len() as u64)).collect();
        let encoded: BTreeSet<String> = sizes.iter().map(|(key, _)| key.clone()).collect();
        let missing = |encoded: &BTreeSet<String>| crate::target::missing_in(&bucket, &sizes, encoded);
        assert_eq!(missing(&encoded).unwrap().len(), 3);

        bucket.put_brotli(&files).unwrap();
        for (_, key, raw) in &cells {
            let wire = std::fs::read(root.join(key)).unwrap();
            assert!(wire.len() < raw.len());
            let mut decoded = Vec::new();
            ::brotli::Decompressor::new(wire.as_slice(), 4096).read_to_end(&mut decoded).unwrap();
            assert_eq!(&decoded, raw);
        }
        assert!(missing(&encoded).unwrap().is_empty(), "the stored length of a cell is not its size");
        let refused = missing(&BTreeSet::new()).unwrap_err();
        assert!(refused.contains("a key is immutable"), "any other key has its size: {refused}");
    }
}
