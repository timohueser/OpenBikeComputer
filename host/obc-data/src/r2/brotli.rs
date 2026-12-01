//! The HTTP representation of content-addressed objects that a product publishes with Brotli.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::{Bucket, Object, Row, Scratch};

const DECODED: &str = "obc-decoded-size";
const ENCODED: &str = "obc-encoded-size";

impl Bucket {
    pub(crate) fn stat_brotli(&self, keys: &[String]) -> Result<BTreeMap<String, Object>, String> {
        Ok(self.stat_rows(keys, false, true)?.into_iter().map(|(key, (object, _))| (key, object)).collect())
    }

    /// The caller has verified the source hashes and selected only missing keys.
    pub(crate) fn put_brotli(&self, files: &[(PathBuf, String)]) -> Result<(), String> {
        if files.is_empty() {
            return Ok(());
        }
        // Each quality-11 encoder holds its own window and search tables.
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
        std::thread::scope(|scope| {
            let (send, results) = mpsc::channel();
            for chunk in files.chunks(files.len().div_ceil(workers)) {
                let send = send.clone();
                scope.spawn(move || {
                    for (file, key) in chunk {
                        let put = self.put_cell(file, key);
                        let failed = put.is_err();
                        if send.send(put).is_err() || failed {
                            break;
                        }
                    }
                });
            }
            drop(send);
            let mut reported = Instant::now();
            let total = files.len();
            eprintln!("obc data: encoding and uploading {total} cell objects");
            for (index, result) in results.into_iter().enumerate() {
                result?;
                let done = index + 1;
                if done == total || reported.elapsed() >= Duration::from_secs(30) {
                    eprintln!("obc data: upload: {done} of {total} cell objects");
                    reported = Instant::now();
                }
            }
            Ok(())
        })
    }

    fn put_cell(&self, file: &Path, key: &str) -> Result<(), String> {
        check_stop()?;
        super::check_key(key)?;
        let scratch = Scratch::new()?;
        let encoded = scratch.0.join("cell.br");
        let encode = || -> io::Result<_> {
            let source = File::open(file)?;
            let size = source.metadata()?.len();
            let mut reader = ::brotli::CompressorReader::new(BufReader::new(source), 64 * 1024, 11, 22);
            let wire = io::copy(&mut reader, &mut File::create(&encoded)?)?;
            Ok((size, wire))
        };
        let (size, wire) = encode().map_err(|e| format!("{}: {e}", file.display()))?;
        let mut args = ["copyto", "--checksum", "--immutable", "--metadata"].map(String::from).to_vec();
        for field in [
            "content-encoding=br".into(),
            "content-type=application/octet-stream".into(),
            format!("cache-control={}", super::s3::IMMUTABLE),
            format!("{DECODED}={size}"),
            format!("{ENCODED}={wire}"),
        ] {
            args.extend(["--metadata-set".into(), field]);
        }
        args.extend([encoded.display().to_string(), self.path(key)]);
        check_stop()?;
        self.checked(&args).map(drop)
    }
}

fn check_stop() -> Result<(), String> {
    if crate::engine::runs::signalled() {
        Err("cell upload stopped".into())
    } else {
        Ok(())
    }
}

impl Row {
    pub(super) fn decoded_size(&self) -> Result<u64, String> {
        let wire = u64::try_from(self.size).map_err(|_| format!("{} has no stored size", self.path))?;
        let field = |key| self.metadata.get(key).map(String::as_str);
        match (field("content-encoding"), field(DECODED), field(ENCODED)) {
            (None | Some("identity"), None, None) => Ok(wire),
            (Some("br"), Some(decoded), Some(encoded)) if encoded.parse() == Ok(wire) => {
                decoded.parse().map_err(|e| format!("{}: {DECODED}: {e}", self.path))
            }
            _ => Err(format!("{}: stored length or Brotli metadata differs", self.path)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn both_representation_lengths_and_the_coding_must_agree() {
        let row = |size, metadata| {
            serde_json::from_value::<Row>(serde_json::json!({"Path":"objects/test","Size":size,"Metadata":metadata}))
                .unwrap()
                .decoded_size()
        };
        let encoded = serde_json::json!({"content-encoding":"br", DECODED:"2100", ENCODED:"44"});
        assert_eq!(row(44, encoded.clone()).unwrap(), 2100);
        assert!(row(43, encoded).is_err());
        assert!(row(44, serde_json::json!({DECODED:"2100", ENCODED:"44"})).is_err());
        assert!(row(44, serde_json::json!({"content-encoding":"br"})).is_err());
        assert_eq!(row(2100, serde_json::json!({})).unwrap(), 2100);
    }

    #[test]
    fn a_local_rclone_remote_preserves_the_cell_encoding_and_reuses_the_upload() {
        if std::process::Command::new("rclone").arg("version").output().is_err() {
            eprintln!("rclone is unavailable, skipping its local-backend integration");
            return;
        }
        let scratch = Scratch::new().unwrap();
        let file = scratch.0.join("map");
        let raw = b"cell data".repeat(512);
        std::fs::write(&file, &raw).unwrap();
        let key = format!("objects/{}", crate::store::sha256_hex(&raw));
        let root = scratch.0.join("bucket");
        let bucket = Bucket::local(&root);
        let keys = std::slice::from_ref(&key);
        let sizes = [(key.clone(), raw.len() as u64)];
        let encoded = keys.iter().cloned().collect();
        let missing = || crate::target::missing_in(&bucket, &sizes, &encoded);
        assert_eq!(missing().unwrap(), keys);
        bucket.put_brotli(&[(file, key.clone())]).unwrap();
        assert!(missing().unwrap().is_empty(), "a repeat publish skips encoding and uploading");
        let wire = std::fs::read(root.join(&key)).unwrap();
        assert!(wire.len() < raw.len());
        let mut decoded = Vec::new();
        ::brotli::Decompressor::new(wire.as_slice(), 4096).read_to_end(&mut decoded).unwrap();
        assert_eq!(decoded, raw);
        File::options().write(true).open(root.join(&key)).unwrap().set_len(1).unwrap();
        assert!(missing().is_err());
    }
}
