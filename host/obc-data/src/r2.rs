//! The one R2 client. rclone moves the bytes; this module builds its remote from the
//! environment and owns the rules for upload, verify and delete.
//!
//! The remote exists only as `RCLONE_CONFIG_OBCR2_*` variables in the environment of the rclone
//! child. A credential is never an argument, because every process on the machine can read argv,
//! and never a connection string, because rclone splits an `https://` endpoint at its colon.

use std::collections::BTreeMap;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod brotli;
pub mod s3;
pub use s3::Remote;

/// The removal history, at the bucket root, so that no prefix delete removes it.
pub const REMOVAL_LOG: &str = "removed.jsonl";

const REMOTE: &str = "obcr2";

/// rclone's exit status for a directory that does not exist.
const DIRECTORY_NOT_FOUND: i32 = 3;

/// The set of environment variables that names a bucket and its credential.
#[derive(Debug, Clone, Copy)]
pub enum Credentials {
    /// `OBC_R2_*`: maps, planner, terrain reference and firmware.
    Main,
    /// `OBC_FIXTURE_R2_*`: the development fixture packages.
    Fixtures,
}

impl Credentials {
    fn prefix(self) -> &'static str {
        match self {
            Self::Main => "OBC_R2",
            Self::Fixtures => "OBC_FIXTURE_R2",
        }
    }
}

/// The uploads and the checks that rclone runs at once, chosen by the owner: most keys are small
/// objects, so requests and not bytes set the time.
const TRANSFERS: &str = "32";
const CHECKERS: &str = "64";

/// The R2 account, bucket and credential that `<PREFIX>_*` names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// `https://<account id>.r2.cloudflarestorage.com`, or `<PREFIX>_ENDPOINT`.
    pub endpoint: String,
    pub bucket: String,
    pub access_key_id: String,
    pub secret_access_key: String,
}

impl Account {
    /// The account of the environment, or the name of the variable that is missing.
    pub fn from_env(credentials: Credentials) -> Result<Self, String> {
        Self::from_vars(credentials, |name| std::env::var(name).ok())
    }

    fn from_vars(credentials: Credentials, var: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let prefix = credentials.prefix();
        let set = |name: &str| var(name).filter(|value| !value.is_empty());
        let need = |suffix: &str| {
            let name = format!("{prefix}_{suffix}");
            set(&name).ok_or_else(|| {
                format!("{name} is not set; put it in ~/.config/openbikecomputer/credentials.env or the environment")
            })
        };
        let bucket = need("BUCKET")?;
        let endpoint = match set(&format!("{prefix}_ENDPOINT")) {
            Some(endpoint) => endpoint,
            None => format!("https://{}.r2.cloudflarestorage.com", need("ACCOUNT_ID")?),
        };
        Ok(Account {
            endpoint,
            bucket,
            access_key_id: need("ACCESS_KEY_ID")?,
            secret_access_key: need("SECRET_ACCESS_KEY")?,
        })
    }
}

/// One object in the bucket.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct Object {
    pub key: String,
    pub bytes: u64,
    /// The upload time that the bucket reports.
    pub modified: String,
}

/// The headers and the overwrite rule of one upload.
#[derive(Debug, Default, Clone, Copy)]
pub struct Upload<'a> {
    pub cache_control: Option<&'a str>,
    pub content_type: Option<&'a str>,
    pub content_encoding: Option<&'a str>,
    /// An object that is already at the key must hold the same bytes; it is never replaced.
    pub immutable: bool,
}

/// What an upload did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Put {
    Uploaded,
    /// An immutable key already held the same bytes; nothing moved.
    AlreadyThere,
}

/// How an object compares with a local file.
enum Comparison {
    Absent,
    Same,
    /// The sizes match, but one side reports no MD5.
    Unproven,
    Differs(String),
}

/// A bucket on R2, or a local directory that stands in for one.
pub struct Bucket {
    root: String,
    env: Vec<(String, String)>,
    secret: Option<String>,
    describe: String,
}

impl Bucket {
    /// The bucket that the environment names, or the name of the variable that is missing.
    ///
    /// `<PREFIX>_LOCAL_DIR` replaces the bucket with a local directory, for tests. Once it is
    /// present, nothing falls through to R2: an empty value, or one beside `<PREFIX>_BUCKET`, is
    /// an error.
    pub fn from_env(credentials: Credentials) -> Result<Self, String> {
        Self::from_vars(credentials, |name| std::env::var(name).ok())
    }

    fn from_vars(credentials: Credentials, var: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let prefix = credentials.prefix();
        let set = |name: &str| var(name).filter(|value| !value.is_empty());
        let local = format!("{prefix}_LOCAL_DIR");
        if let Some(dir) = var(&local) {
            if dir.is_empty() {
                return Err(format!("{local} is empty; name a directory, or unset it to use R2"));
            }
            if set(&format!("{prefix}_BUCKET")).is_some() {
                return Err(format!("{local} and {prefix}_BUCKET are both set; unset one"));
            }
            return Ok(Self::local(Path::new(&dir)));
        }
        let Account { endpoint, bucket, access_key_id, secret_access_key: secret } =
            Account::from_vars(credentials, var)?;
        let env = [
            ("TYPE", "s3".to_string()),
            ("PROVIDER", "Cloudflare".to_string()),
            ("REGION", "auto".to_string()),
            ("ENDPOINT", endpoint.clone()),
            ("ACCESS_KEY_ID", access_key_id),
            ("SECRET_ACCESS_KEY", secret.clone()),
            ("NO_CHECK_BUCKET", "true".to_string()),
        ];
        Ok(Self {
            root: format!("{REMOTE}:{bucket}"),
            env: env.into_iter().map(|(key, value)| (format!("RCLONE_CONFIG_OBCR2_{key}"), value)).collect(),
            secret: Some(secret),
            describe: format!("r2 bucket {bucket} via {endpoint}"),
        })
    }

    /// A local directory as the bucket, through rclone's `local` backend.
    pub fn local(dir: &Path) -> Self {
        let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
        Self {
            root: format!("{REMOTE}:{}", dir.display()),
            env: vec![("RCLONE_CONFIG_OBCR2_TYPE".into(), "local".into())],
            secret: None,
            describe: format!("local directory {}", dir.display()),
        }
    }

    /// The folder `prefix` of the bucket as a bucket; the bucket itself when `prefix` is empty.
    pub fn within(mut self, prefix: &str) -> Self {
        if !prefix.is_empty() {
            self.root = format!("{}/{prefix}", self.root);
            self.describe = format!("{}, folder {prefix}", self.describe);
        }
        self
    }

    /// Where the bucket is. It never holds a credential.
    pub fn describe(&self) -> &str {
        &self.describe
    }

    /// Every object under the folder `prefix`. A prefix that names an object is refused.
    pub fn list(&self, prefix: &str) -> Result<Vec<Object>, String> {
        check_key(prefix)?;
        if self.stat(&[prefix.to_string()])?.contains_key(prefix) {
            return Err(format!("{prefix} names an object, not a folder; name it as a key"));
        }
        let rows = self.lsjson(format!("{}/{prefix}", self.root), &[])?;
        rows.into_iter().map(|row| row.object(&format!("{prefix}/"))).collect()
    }

    /// The objects of `keys` that the bucket holds. A key that it does not hold is absent from
    /// the map. rclone lists each folder that holds a key, so the key of [`Bucket::list`] can be
    /// a folder.
    pub fn stat(&self, keys: &[String]) -> Result<BTreeMap<String, Object>, String> {
        Ok(self.stat_rows(keys, &[])?.into_values().map(|(object, _)| (object.key.clone(), object)).collect())
    }

    /// As [`Bucket::stat`], with one request for each key and no listing, so the requests do not
    /// follow the size of the bucket.
    pub fn stat_each(&self, keys: &[String]) -> Result<BTreeMap<String, Object>, String> {
        let rows = self.stat_rows(keys, &["--no-traverse", "--checkers", CHECKERS])?;
        Ok(rows.into_values().map(|(object, _)| (object.key.clone(), object)).collect())
    }

    /// Download one object into `file`.
    pub fn get(&self, key: &str, file: &Path) -> Result<(), String> {
        check_key(key)?;
        self.checked(&["copyto".into(), self.path(key), file.display().to_string()]).map(drop)
    }

    /// The bytes of `key`, or `None` when the bucket does not hold it.
    pub fn read(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        if !self.stat(&[key.to_string()])?.contains_key(key) {
            return Ok(None);
        }
        Ok(Some(self.checked(&["cat".into(), self.path(key)])?.stdout))
    }

    /// Upload `file` to `key`. rclone skips an object that already holds the same checksum.
    pub fn put(&self, file: &Path, key: &str, upload: &Upload) -> Result<Put, String> {
        check_key(key)?;
        if upload.immutable {
            let rule = "the object is immutable, so it is not replaced";
            match self.compare(file, key)? {
                Comparison::Absent => {}
                Comparison::Same => return Ok(Put::AlreadyThere),
                Comparison::Differs(why) => return Err(format!("{why}; {rule}")),
                Comparison::Unproven => {
                    return Err(format!("{key}: the bucket reports no MD5, so equal bytes cannot be proven; {rule}"))
                }
            }
        }
        self.checked(&put_args(&absolute(file)?, &self.path(key), upload))?;
        Ok(Put::Uploaded)
    }

    /// Upload each `(file, key)` with one rclone call and the same headers. It asks the bucket
    /// nothing, so its requests are the upload of each key: a key is written whatever it holds,
    /// and the caller names only keys that the bucket lacks.
    pub fn put_many(&self, files: &[(PathBuf, String)], upload: &Upload) -> Result<(), String> {
        if upload.immutable {
            return Err("a batch upload does not check immutable keys; upload only keys that the bucket lacks".into());
        }
        if files.is_empty() {
            return Ok(());
        }
        let scratch = Scratch::new()?;
        let staged = scratch.0.join("files");
        let mut keys = String::new();
        for (file, key) in files {
            check_key(key)?;
            let link = staged.join(key);
            let parent = link.parent().expect("a key has a parent folder in the staging folder");
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(absolute(file)?, &link).map_err(|e| format!("{}: {e}", link.display()))?;
            #[cfg(not(unix))]
            std::fs::copy(file, &link).map_err(|e| format!("{}: {e}", link.display()))?;
            keys += &format!("{key}\n");
        }
        let list = scratch.0.join("keys.txt");
        std::fs::write(&list, keys).map_err(|e| format!("{}: {e}", list.display()))?;
        // Without a look at the destination before a PUT or a HEAD after it. A second try of
        // rclone would send every file again, so there is one.
        let mut args: Vec<String> =
            ["copy", "--no-check-dest", "--s3-no-head", "--retries", "1", "--copy-links", "--transfers", TRANSFERS]
                .map(String::from)
                .into();
        args.push("--files-from-raw".into());
        args.push(list.display().to_string());
        args.extend(headers(upload));
        args.extend([staged.display().to_string(), self.root.clone()]);
        // rclone skips a listed file that it does not find, without an error.
        match self.copy_with_progress(&args, files.len())? {
            sent if sent == files.len() as u64 => Ok(()),
            sent => Err(format!("rclone copy sent {sent} of {} files", files.len())),
        }
    }

    /// Run the rclone copy `args` of `files` files, write a progress line to stderr every 30
    /// seconds and at the end, and give the number of files that it sent.
    fn copy_with_progress(&self, args: &[String], files: usize) -> Result<u64, String> {
        let mut child = self
            .command(args)
            .args(["--use-json-log", "--stats", "30s", "--stats-log-level", "NOTICE"])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(rclone_missing)?;
        let (mut stderr, mut sent) = (String::new(), 0);
        for line in std::io::BufReader::new(child.stderr.take().expect("stderr is piped")).split(b'\n') {
            let line = String::from_utf8_lossy(&line.map_err(|e| format!("rclone: {e}"))?).into_owned();
            match serde_json::from_str::<Logged>(&line) {
                Ok(Logged { stats: Some(stats) }) => {
                    eprintln!("obc data: upload: {}", stats.progress(files));
                    sent = stats.transfers;
                }
                _ => stderr += &format!("{line}\n"),
            }
        }
        let status = child.wait().map_err(|e| format!("rclone: {e}"))?;
        self.success(Output { status, stdout: Vec::new(), stderr: stderr.into_bytes() }, &args[0])?;
        Ok(sent)
    }

    /// Prove that `key` holds the bytes of `file`: the same size, and the same MD5 when both
    /// sides know it.
    pub fn verify(&self, file: &Path, key: &str) -> Result<(), String> {
        match self.compare(file, key)? {
            Comparison::Same | Comparison::Unproven => Ok(()),
            Comparison::Absent => Err(format!("{key}: not in {}", self.describe)),
            Comparison::Differs(why) => Err(why),
        }
    }

    fn compare(&self, file: &Path, key: &str) -> Result<Comparison, String> {
        let rows = self.lsjson(absolute(file)?.display().to_string(), &["--hash", "--hash-type", "MD5"])?;
        let (want, want_md5) = single(rows).ok_or_else(|| format!("{}: not a file", file.display()))?;
        let Some((have, have_md5)) = self.stat_rows(&[key.to_string()], &["--hash", "--hash-type", "MD5"])?.remove(key)
        else {
            return Ok(Comparison::Absent);
        };
        if have.bytes != want.bytes {
            let why = format!("{key}: holds {} bytes, but {} has {}", have.bytes, file.display(), want.bytes);
            return Ok(Comparison::Differs(why));
        }
        Ok(match (have_md5, want_md5) {
            (Some(have_md5), Some(want_md5)) if have_md5 != want_md5 => {
                Comparison::Differs(format!("{key}: MD5 {have_md5} differs from {} ({want_md5})", file.display()))
            }
            (Some(_), Some(_)) => Comparison::Same,
            _ => Comparison::Unproven,
        })
    }

    /// The objects of `keys`, for a delete. A key that the bucket does not hold is refused, and
    /// so is [`REMOVAL_LOG`].
    pub fn plan_delete(&self, keys: &[String]) -> Result<Vec<Object>, String> {
        if keys.is_empty() {
            return Err("that names no object in the bucket".into());
        }
        refuse_removal_log(keys.iter().map(String::as_str))?;
        let found = self.stat(keys)?;
        let missing: Vec<&str> = keys.iter().filter(|key| !found.contains_key(*key)).map(String::as_str).collect();
        if !missing.is_empty() {
            return Err(format!("{} does not hold {}", self.describe, missing.join(", ")));
        }
        Ok(found.into_values().collect())
    }

    /// Delete `objects`. The removal log goes first: a line for a delete that then fails is a
    /// smaller loss than a delete with no line.
    pub fn delete(&self, objects: &[Object], reason: &str) -> Result<(), String> {
        if objects.is_empty() {
            return Err("no object to delete".into());
        }
        refuse_removal_log(objects.iter().map(|object| object.key.as_str()))?;
        for object in objects {
            check_key(&object.key)?;
        }
        let scratch = Scratch::new()?;
        let log = scratch.0.join(REMOVAL_LOG);
        if self.stat(&[REMOVAL_LOG.to_string()])?.is_empty() {
            std::fs::write(&log, "").map_err(|e| format!("{}: {e}", log.display()))?;
        } else {
            self.get(REMOVAL_LOG, &log)?;
        }
        let mut history = std::fs::read_to_string(&log).map_err(|e| format!("{}: {e}", log.display()))?;
        history.push_str(&removal_lines(objects, reason, &user(), &crate::date::timestamp(crate::date::now())));
        std::fs::write(&log, history).map_err(|e| format!("{}: {e}", log.display()))?;
        self.put(&log, REMOVAL_LOG, &Upload::default())?;

        let list = scratch.0.join("delete.txt");
        let keys: String = objects.iter().map(|object| format!("{}\n", object.key)).collect();
        std::fs::write(&list, keys).map_err(|e| format!("{}: {e}", list.display()))?;
        let args = ["delete", &self.root, "--checkers", CHECKERS, "--files-from-raw", &list.display().to_string()]
            .map(String::from);
        if let Err(error) = self.checked(&args) {
            let keys: Vec<String> = objects.iter().map(|object| object.key.clone()).collect();
            let remain =
                self.stat(&keys).map_or("unknown".into(), |found| found.into_keys().collect::<Vec<_>>().join(" "));
            return Err(format!("{error}; still in the bucket: {remain}"));
        }
        Ok(())
    }

    fn path(&self, key: &str) -> String {
        format!("{}/{key}", self.root)
    }

    fn stat_rows(&self, keys: &[String], flags: &[&str]) -> Result<BTreeMap<String, (Object, Option<String>)>, String> {
        if keys.is_empty() {
            return Ok(BTreeMap::new());
        }
        for key in keys {
            check_key(key)?;
        }
        let scratch = Scratch::new()?;
        let list = scratch.0.join("keys.txt");
        std::fs::write(&list, keys.iter().map(|key| format!("{key}\n")).collect::<String>())
            .map_err(|e| format!("{}: {e}", list.display()))?;
        let mut extra = vec!["--files-from-raw", list.to_str().ok_or("scratch path is not UTF-8")?];
        extra.extend(flags);
        let mut found = BTreeMap::new();
        for row in self.lsjson(self.root.clone(), &extra)? {
            let md5 = row.hashes.get("md5").filter(|value| !value.is_empty()).cloned();
            let object = row.object("")?;
            found.insert(object.key.clone(), (object, md5));
        }
        Ok(found)
    }

    /// The files under `path`, with their upload times. A folder that does not exist is empty.
    fn lsjson(&self, path: String, extra: &[&str]) -> Result<Vec<Row>, String> {
        let mut args: Vec<String> =
            ["lsjson", "--recursive", "--files-only", "--use-server-modtime", "--no-mimetype"].map(String::from).into();
        args.extend(extra.iter().map(|arg| arg.to_string()));
        args.push(path);
        let out = self.run(&args)?;
        if out.status.code() == Some(DIRECTORY_NOT_FOUND) {
            return Ok(Vec::new());
        }
        serde_json::from_slice(&self.success(out, "lsjson")?.stdout).map_err(|e| format!("rclone lsjson: {e}"))
    }

    fn command(&self, args: &[String]) -> Command {
        let mut command = Command::new("rclone");
        command.envs(self.env.iter().map(|(key, value)| (key, value))).args(args).stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[String]) -> Result<Output, String> {
        self.command(args).output().map_err(rclone_missing)
    }

    fn checked(&self, args: &[String]) -> Result<Output, String> {
        self.success(self.run(args)?, &args[0])
    }

    fn success(&self, out: Output, command: &str) -> Result<Output, String> {
        if out.status.success() {
            return Ok(out);
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        let line = stderr.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("no message");
        let json = serde_json::from_str::<serde_json::Value>(line).ok();
        let reason = json.as_ref().and_then(|json| json["msg"].as_str()).unwrap_or(line);
        Err(self.redact(&format!("rclone {command} failed: {reason}")))
    }

    /// A backstop: the secret is not in argv, but no rclone message may carry it into a log.
    fn redact(&self, text: &str) -> String {
        match &self.secret {
            Some(secret) if !secret.is_empty() => text.replace(secret.as_str(), "***"),
            _ => text.to_string(),
        }
    }
}

fn rclone_missing(error: std::io::Error) -> String {
    format!("rclone: {error}; the R2 client needs rclone on PATH (https://rclone.org/install/)")
}

/// A line of rclone's JSON log.
#[derive(Deserialize)]
struct Logged {
    stats: Option<Stats>,
}

/// The totals of an rclone copy so far.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stats {
    /// The bytes sent.
    bytes: u64,
    /// The files sent.
    transfers: u64,
    /// Bytes per second.
    speed: f64,
    /// Seconds since the copy started.
    elapsed_time: f64,
}

impl Stats {
    /// The files sent of `files`, the bytes sent, the rate and the time left.
    fn progress(&self, files: usize) -> String {
        let (files, done) = (files as u64, self.transfers);
        let (sent, rate) = (crate::engine::runs::bytes(self.bytes), crate::engine::runs::bytes(self.speed as u64));
        let mut line = format!("{done} of {files} files, {sent} sent at {rate}/s");
        if done > 0 && done < files {
            let left = self.elapsed_time * (files - done) as f64 / done as f64;
            line += &format!(", {} left", crate::engine::runs::duration((left * 1000.0) as u64));
        }
        line
    }
}

/// Refuse a write of an older publisher once the bucket has the `release.json` of `obc data`: from
/// then on, only `obc data update` changes what the bucket serves.
pub fn refuse_older_publish(bucket: &Bucket) -> Result<(), String> {
    let serving = crate::release::SERVING;
    if bucket.stat(&[serving.to_string()])?.contains_key(serving) {
        return Err(format!("the bucket has `{serving}`: `obc data update` publishes to it, and nothing else"));
    }
    Ok(())
}

/// Whether `obc data` writes `key`: `release.json`, `lock.json`, `planner/next.json`, a pointer, or
/// a key under `objects/` or `releases/`.
pub fn owned(key: &str) -> bool {
    ["release.json", "lock.json", crate::release::NEXT].contains(&key)
        || crate::release::POINTERS.contains(&key)
        || ["objects/", "releases/"].iter().any(|prefix| key.starts_with(prefix))
}

/// Whether `key` is of the legacy pipelines: under `cell-catalog/`, `planner/` or `reference/`.
pub fn legacy(key: &str) -> bool {
    ["cell-catalog/", "planner/", "reference/"].iter().any(|prefix| key.starts_with(prefix))
}

fn refuse_removal_log<'a>(mut keys: impl Iterator<Item = &'a str>) -> Result<(), String> {
    if keys.any(|key| key == REMOVAL_LOG) {
        return Err(format!("{REMOVAL_LOG} is the removal history; the client never deletes it"));
    }
    Ok(())
}

/// A local path as rclone must see it: absolute, so that a `:` in it never reads as a remote, and
/// through every link, because rclone uploads no link.
fn absolute(file: &Path) -> Result<PathBuf, String> {
    std::fs::canonicalize(file).map_err(|e| format!("{}: {e}", file.display()))
}

/// A key or a prefix inside the bucket: never the root, no empty, `.` or `..` part, and no
/// control character, because rclone reads key lists one line per key.
pub(crate) fn check_key(key: &str) -> Result<(), String> {
    if key.chars().any(char::is_control) || key.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return Err(format!("{key:?} does not name an object or folder inside the bucket"));
    }
    Ok(())
}

fn put_args(file: &Path, target: &str, upload: &Upload) -> Vec<String> {
    let mut args = vec!["copyto".to_string(), "--checksum".to_string()];
    args.extend(headers(upload));
    args.extend([file.display().to_string(), target.to_string()]);
    args
}

fn headers(upload: &Upload) -> Vec<String> {
    let mut args = Vec::new();
    let fields = [
        ("Cache-Control", upload.cache_control),
        ("Content-Type", upload.content_type),
        ("Content-Encoding", upload.content_encoding),
    ];
    for (header, value) in fields {
        if let Some(value) = value {
            args.extend(["--header-upload".to_string(), format!("{header}: {value}")]);
        }
    }
    args
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Row {
    path: String,
    size: i64,
    #[serde(default)]
    mod_time: String,
    #[serde(default)]
    hashes: BTreeMap<String, String>,
}

impl Row {
    fn object(self, prefix: &str) -> Result<Object, String> {
        let key = format!("{prefix}{}", self.path);
        let bytes = u64::try_from(self.size).map_err(|_| format!("{key}: rclone reports no size"))?;
        Ok(Object { key, bytes, modified: self.mod_time })
    }
}

fn single(rows: Vec<Row>) -> Option<(Object, Option<String>)> {
    let [row]: [Row; 1] = rows.try_into().ok()?;
    let md5 = row.hashes.get("md5").filter(|value| !value.is_empty()).cloned();
    Some((row.object("").ok()?, md5))
}

/// The lines that a delete appends to [`REMOVAL_LOG`]: who removed each object, when, its size
/// and why. The layout is that of Python's `json.dumps(sort_keys=True)`, ASCII escapes included.
fn removal_lines(objects: &[Object], reason: &str, by: &str, when: &str) -> String {
    let text = |value: &str| {
        let json = serde_json::Value::from(value).to_string();
        json.encode_utf16()
            .map(|u| if u < 0x7f { char::from(u as u8).to_string() } else { format!("\\u{u:04x}") })
            .collect::<String>()
    };
    objects
        .iter()
        .map(|object| {
            format!(
                "{{\"by\": {}, \"bytes\": {}, \"key\": {}, \"reason\": {}, \"removed\": {}}}\n",
                text(by),
                object.bytes,
                text(&object.key),
                text(reason),
                text(when)
            )
        })
        .collect()
}

/// The login name, in the order of Python's `getpass.getuser`: the environment, then the
/// account database.
fn user() -> String {
    let from_env = ["LOGNAME", "USER", "LNAME", "USERNAME"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()));
    from_env
        .or_else(|| {
            let out = Command::new("id").arg("-un").output().ok().filter(|out| out.status.success())?;
            Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|name| !name.is_empty())
        })
        .unwrap_or_else(|| "unknown".into())
}

/// A temporary directory that is removed when it goes out of scope.
pub(crate) struct Scratch(pub(crate) PathBuf);

impl Scratch {
    pub(crate) fn new() -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!("obc-r2-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::hex;
    use md5::Digest;
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};

    fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: BTreeMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn the_credential_rides_the_environment_and_never_argv() {
        let bucket = Bucket::from_vars(
            Credentials::Fixtures,
            vars(&[
                ("OBC_FIXTURE_R2_BUCKET", "fixtures"),
                ("OBC_FIXTURE_R2_ACCOUNT_ID", "acct"),
                ("OBC_FIXTURE_R2_ACCESS_KEY_ID", "abc"),
                ("OBC_FIXTURE_R2_SECRET_ACCESS_KEY", "hunter2"),
            ]),
        )
        .unwrap();
        let env: BTreeMap<_, _> = bucket.env.iter().cloned().collect();
        assert_eq!(env["RCLONE_CONFIG_OBCR2_ENDPOINT"], "https://acct.r2.cloudflarestorage.com");
        assert_eq!(env["RCLONE_CONFIG_OBCR2_SECRET_ACCESS_KEY"], "hunter2");
        let args = put_args(Path::new("a.bin"), &bucket.path("x/a.bin"), &Upload::default());
        assert!(!args.join(" ").contains("hunter2") && !bucket.describe().contains("hunter2"));
        assert_eq!(bucket.redact("403: secret_access_key=hunter2"), "403: secret_access_key=***");

        let missing = Bucket::from_vars(Credentials::Main, vars(&[("OBC_R2_BUCKET", "maps")])).err().unwrap();
        assert!(missing.starts_with("OBC_R2_ACCOUNT_ID is not set"), "{missing}");
    }

    /// A request that [`s3`] got: its method and path, its `Content-Encoding` and `Content-Type`,
    /// and its body.
    type Seen = (String, [Option<String>; 2], Vec<u8>);

    /// A stand-in for the S3 API of the bucket `maps`, which holds each key of `held` with its
    /// stored length. It answers the HEAD and the PUT of a key, and no listing: each other request
    /// gets a 404. It logs every request.
    fn s3(runtime: &tokio::runtime::Runtime, held: &[(&str, u64)]) -> (Bucket, Arc<Mutex<Vec<Seen>>>) {
        use axum::http::{Method, Response, StatusCode};
        let held: BTreeMap<String, u64> = held.iter().map(|(key, bytes)| (format!("/maps/{key}"), *bytes)).collect();
        let log = Arc::<Mutex<Vec<Seen>>>::default();
        let seen = log.clone();
        let answer = move |request: axum::extract::Request| {
            let (held, seen) = (held.clone(), seen.clone());
            async move {
                let (parts, body) = request.into_parts();
                let body = axum::body::to_bytes(body, usize::MAX).await.unwrap().to_vec();
                let header = |name: &str| parts.headers.get(name).map(|value| value.to_str().unwrap().to_string());
                let headers = [header("content-encoding"), header("content-type")];
                let answer = Response::builder().header("last-modified", "Thu, 01 Jan 2026 00:00:00 GMT");
                let answer = match (&parts.method, held.get(parts.uri.path())) {
                    (&Method::HEAD, Some(bytes)) => answer.header("content-length", *bytes),
                    (&Method::PUT, _) => answer.header("etag", format!("\"{}\"", hex(&md5::Md5::digest(&body)))),
                    _ => answer.status(StatusCode::NOT_FOUND),
                };
                seen.lock().unwrap().push((format!("{} {}", parts.method, parts.uri.path()), headers, body));
                answer.body(axum::body::Body::empty()).unwrap()
            }
        };
        let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        runtime.spawn(async move { axum::serve(listener, axum::Router::new().fallback(answer)).await.unwrap() });
        let account = [
            ("OBC_R2_BUCKET", "maps"),
            ("OBC_R2_ENDPOINT", endpoint.as_str()),
            ("OBC_R2_ACCESS_KEY_ID", "abc"),
            ("OBC_R2_SECRET_ACCESS_KEY", "secret"),
        ];
        let mut bucket = Bucket::from_vars(Credentials::Main, vars(&account)).unwrap();
        // rclone loads a certificate bundle that the environment names, also for plain HTTP.
        bucket.env.push(("AWS_CA_BUNDLE".into(), String::new()));
        (bucket, log)
    }

    #[test]
    fn the_check_and_the_upload_of_a_release_send_one_request_for_each_key_and_list_nothing() {
        use crate::target::{missing_in, upload_in};
        use std::io::Read;
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let scratch = Scratch::new().unwrap();
        let raw = b"cell".repeat(2048);
        let file = |name: &str| {
            let path = scratch.0.join(name);
            std::fs::write(&path, &raw).unwrap();
            path
        };
        let cells: BTreeSet<String> = ["objects/cell", "objects/kept-cell"].map(String::from).into();
        // The kept cell is stored encoded: its stored length is not its size.
        let (bucket, log) = s3(&runtime, &[("objects/kept", 5), ("objects/kept-cell", 3)]);

        // As a publish does: ask for each key of the release, then upload those that the bucket lacks.
        let size = raw.len() as u64;
        let release = [
            ("objects/cell", size),
            ("objects/kept", 5),
            ("objects/kept-cell", size),
            ("releases/a/0-255.pbf", size),
            ("releases/a/plain.txt", size),
        ]
        .map(|(key, bytes)| (key.to_string(), bytes));
        let lacks = missing_in(&bucket, &release, &cells).unwrap();
        assert_eq!(lacks, ["objects/cell", "releases/a/0-255.pbf", "releases/a/plain.txt"]);
        let files: Vec<(PathBuf, String)> =
            lacks.iter().map(|key| (file(&key.replace('/', "-")), key.clone())).collect();
        upload_in(&bucket, &files, &cells).unwrap();

        let log = log.lock().unwrap();
        let mut requests: Vec<&str> = log.iter().map(|(request, _, _)| request.as_str()).collect();
        requests.sort();
        let each = [
            "HEAD /maps/objects/cell",
            "HEAD /maps/objects/kept",
            "HEAD /maps/objects/kept-cell",
            "HEAD /maps/releases/a/0-255.pbf",
            "HEAD /maps/releases/a/plain.txt",
            "PUT /maps/objects/cell",
            "PUT /maps/releases/a/0-255.pbf",
            "PUT /maps/releases/a/plain.txt",
        ];
        assert_eq!(requests, each, "nothing lists, and no upload looks at its key before or after");
        let put = |key: &str| log.iter().find(|(request, _, _)| request == &format!("PUT /maps/{key}")).unwrap();
        let (_, [encoding, _], wire) = put("objects/cell");
        let mut decoded = Vec::new();
        ::brotli::Decompressor::new(wire.as_slice(), 4096).read_to_end(&mut decoded).unwrap();
        assert_eq!((encoding.as_deref(), decoded), (Some("br"), raw.clone()));
        let (_, [encoding, kind], wire) = put("releases/a/plain.txt");
        assert_eq!((encoding, kind.as_deref(), wire), (&None, Some("text/plain; charset=utf-8"), &raw));
        let (_, [_, kind], _) = put("releases/a/0-255.pbf");
        assert_eq!(kind.as_deref(), Some("application/x-protobuf"), "a type that Cloudflare compresses");
    }

    #[test]
    fn a_present_local_dir_never_falls_through_to_r2() {
        let r2 = [("OBC_R2_ACCOUNT_ID", "acct"), ("OBC_R2_ACCESS_KEY_ID", "abc"), ("OBC_R2_SECRET_ACCESS_KEY", "s")];
        let local = Bucket::from_vars(Credentials::Main, vars(&[("OBC_R2_LOCAL_DIR", "/tmp/bucket")])).unwrap();
        assert_eq!(local.describe(), "local directory /tmp/bucket");
        let empty = Bucket::from_vars(Credentials::Main, vars(&[r2[0], r2[1], r2[2], ("OBC_R2_LOCAL_DIR", "")]));
        assert!(empty.err().unwrap().contains("OBC_R2_LOCAL_DIR is empty"));
        let both = vars(&[r2[0], r2[1], r2[2], ("OBC_R2_LOCAL_DIR", "/tmp/b"), ("OBC_R2_BUCKET", "maps")]);
        assert!(Bucket::from_vars(Credentials::Main, both).err().unwrap().contains("both set"));
    }

    #[test]
    fn upload_sets_checksum_and_cache_headers() {
        let upload = Upload {
            cache_control: Some("public, max-age=31536000, immutable"),
            content_type: Some("application/json"),
            ..Upload::default()
        };
        assert_eq!(
            put_args(Path::new("/tmp/a.json"), "obcr2:maps/a.json", &upload),
            [
                "copyto",
                "--checksum",
                "--header-upload",
                "Cache-Control: public, max-age=31536000, immutable",
                "--header-upload",
                "Content-Type: application/json",
                "/tmp/a.json",
                "obcr2:maps/a.json"
            ]
        );
    }

    #[test]
    fn upload_progress_counts_files_and_estimates_the_time_left() {
        let line = r#"{"level":"warning","stats":{"bytes":1200000000,"transfers":7012,"speed":10200000.5,"elapsedTime":1380.0,"totalTransfers":4100}}"#;
        let Logged { stats: Some(stats) } = serde_json::from_str(line).unwrap() else { panic!("{line}") };
        assert_eq!(stats.progress(29_171), "7012 of 29171 files, 1.20 GB sent at 10.2 MB/s, 1h 12m left");
        assert_eq!(stats.progress(7_012), "7012 of 7012 files, 1.20 GB sent at 10.2 MB/s");
        let error: Logged = serde_json::from_str(r#"{"level":"error","msg":"Failed to copy"}"#).unwrap();
        assert!(error.stats.is_none());
    }

    #[test]
    fn the_removal_log_keeps_the_python_layout() {
        let object = Object { key: "uploads/a.obcm".into(), bytes: 17, modified: String::new() };
        assert_eq!(
            removal_lines(&[object], "a stray \"upload\" by Zoë 🚲\u{7f}", "rider", "2026-01-02T03:04:05Z"),
            "{\"by\": \"rider\", \"bytes\": 17, \"key\": \"uploads/a.obcm\", \"reason\": \"a stray \\\"upload\\\" by \
             Zo\\u00eb \\ud83d\\udeb2\\u007f\", \"removed\": \"2026-01-02T03:04:05Z\"}\n"
        );
    }

    #[test]
    fn the_bucket_root_is_never_a_key() {
        for key in ["", "/", "a//b", "./a", "a/..", "/a", "a\nb", "a\tb"] {
            assert!(check_key(key).is_err(), "{key:?}");
        }
        assert!(check_key("cell-catalog/cells").is_ok());
    }
}
