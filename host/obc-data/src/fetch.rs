//! Fetchers: the only code that uses the network. A fetch puts the files of one source version in
//! the store and records them in the snapshot of that version.

pub mod archive;
pub mod capture;
pub mod http;
pub mod osm;
mod pace;
mod tools;
pub mod upstream;

pub use tools::basemap_jar;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use self::archive::Archive;
use self::http::{Expect, Http};
use crate::date;
use crate::sources::{FetchKind, Keep, Registry, Source, VersionScheme, WIKI_INPUTS};
use crate::store::{FileRecord, Requested, Snapshot, Store};

pub struct Request<'a> {
    /// Check current revisions even when an identity request is pinned.
    pub refresh: bool,
    pub source: &'a Source,
    /// `None` takes the newest version upstream has. A URL of the `http` fetcher with `{version}`
    /// or `{yymmdd}` cannot give it; the `geofabrik` and `osm` fetchers find the newest day.
    pub version: Option<String>,
    /// A value for each `{name}` of the URL but `{version}` and `{yymmdd}`, `from=` of the `osm`
    /// fetcher, or the `NAME=VALUE` of a program fetcher. A name may repeat: one file per value.
    pub params: Vec<(String, String)>,
}

/// Fetch the files of `request` into the store, or find them there. The snapshot that comes back
/// holds the requested files, in the order of the request. A request with `params` is recorded,
/// so a step input with the same params knows its files without the network.
pub fn fetch(root: &Path, store: &Store, http: &Http, request: &Request) -> Result<Snapshot, String> {
    fetch_recorded(root, store, http, request, &[])
}

/// [`fetch`], with the names of the files of a prepared version that a step reads: a fetch of a
/// prepared version gives its manifest and only these files.
pub(crate) fn fetch_recorded(
    root: &Path,
    store: &Store,
    http: &Http,
    request: &Request,
    names: &[String],
) -> Result<Snapshot, String> {
    let _using = store.using()?;
    let snapshot = fetch_files(root, store, http, request, names)?;
    if !request.params.is_empty() {
        let files = snapshot.files.iter().map(|file| file.name.clone()).collect();
        let record = Requested { version: snapshot.version.clone(), params: request.params.clone(), files };
        store.put_requested(&snapshot.source, &record)?;
    }
    Ok(snapshot)
}

fn fetch_files(
    root: &Path,
    store: &Store,
    http: &Http,
    request: &Request,
    names: &[String],
) -> Result<Snapshot, String> {
    let source = request.source;
    match source.fetch.kind {
        FetchKind::Github if source.id == "protomaps-basemaps" => tools::basemap(root, store, http, request),
        FetchKind::Http | FetchKind::Glo30 | FetchKind::Github => {
            files(root, store, http, request).map_err(|error| http::shown_in(&error))
        }
        FetchKind::Geofabrik => osm::extract(root, store, http, request),
        // Only the producer of `terrain` reads a national model, through its adapter.
        FetchKind::Dtm | FetchKind::ByHand if source.id.starts_with("dtm-") => Err(format!(
            "source `{}` is read through `terrain`: obc data source prepare terrain --region REGION",
            source.id
        )),
        // Only the producer of `wiki` reads the Wikimedia sources, on the machine that prepares.
        FetchKind::Capture if WIKI_INPUTS.contains(&source.id.as_str()) => {
            Err(format!("source `{}` is read through `wiki`", source.id))
        }
        FetchKind::Capture => capture::run(root, store, http.archive(source), request),
        FetchKind::Dtm | FetchKind::ByHand => Err(format!(
            "source `{}`: a person downloads it from {}",
            source.id,
            source.fetch.url.as_deref().unwrap_or_default()
        )),
        FetchKind::Installed => Err(format!("source `{}` is installed, not fetched", source.id)),
        // A plan names a file that it reads as the param `file`.
        FetchKind::Prepared => {
            let files = request.params.iter().filter(|(name, _)| name == "file").map(|(_, path)| path.clone());
            crate::prepared::fetch(
                http.roots(),
                store,
                request,
                &names.iter().cloned().chain(files).collect::<Vec<_>>(),
            )
        }
    }
}

/// Fetch the source `id` of the repository above the current directory, or else above the running
/// program: at `version`, or else at the newest version upstream. Each file comes with its object.
/// This is `obc data fetch` for code that links the library.
///
/// Without a version, when the request for the newest version upstream gets no connection
/// or times out, the newest version in the store that has the requested files serves, with a
/// warning, so a bake works offline. Every other error stays an error.
pub fn live(id: &str, version: Option<&str>, params: Vec<(String, String)>) -> Result<Fetched, LiveError> {
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let root = crate::find_root(&cwd).ok_or("no data/sources.toml above the current directory")?;
    let store = Store::open().map_err(String::from)?;
    let registry = Registry::load(&root)?;
    let source = registry.sources.iter().find(|s| s.id == id).ok_or_else(|| format!("no source `{id}`"))?;
    let version = version.map(str::to_string);
    let newest = version.is_none();
    let snapshot = match fetch(
        &root,
        &store,
        &Http::new(),
        &Request { refresh: false, source, version, params: params.clone() },
    ) {
        Ok(snapshot) => snapshot,
        Err(error) if http::not_found(&error) => return Err(LiveError::NotFound(error)),
        Err(error) if newest && http::unreachable(&error) => match newest_stored(&store, id, &params)? {
            Some(snapshot) => {
                eprintln!("obc data: {error}; using `{id}` {} from the store", snapshot.version);
                snapshot
            }
            None => return Err(LiveError::Failed(error)),
        },
        Err(error) => return Err(LiveError::Failed(error)),
    };
    let paths = snapshot.files.iter().map(|file| store.object(&file.sha256)).collect();
    Ok(Fetched { snapshot, paths })
}

/// Why [`live`] failed.
#[derive(Debug)]
pub enum LiveError {
    /// Upstream answered 404: it has no such file, such as a GLO-30 tile at sea.
    NotFound(String),
    Failed(String),
}

impl From<String> for LiveError {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

impl From<&str> for LiveError {
    fn from(error: &str) -> Self {
        Self::Failed(error.into())
    }
}

impl From<LiveError> for String {
    fn from(error: LiveError) -> Self {
        match error {
            LiveError::NotFound(error) | LiveError::Failed(error) => error,
        }
    }
}

/// The newest record of `source` in the store, by retrieval, with every requested file and its
/// object: the files that a fetch with `params` recorded, or every file without `params`.
fn newest_stored(store: &Store, source: &str, params: &[(String, String)]) -> Result<Option<Snapshot>, String> {
    let mut found: Vec<Snapshot> = Vec::new();
    if params.is_empty() {
        found.extend(store.paramless_snapshots(source)?);
    } else {
        for request in store.requests(source, params)? {
            found.extend(recorded(store, source, &request.version, params)?);
        }
    }
    found.retain(|snapshot| !snapshot.files.is_empty() && snapshot.files.iter().all(|f| store.has(&f.sha256)));
    Ok(found.into_iter().max_by_key(|snapshot| snapshot.files.iter().map(|file| file.retrieved.clone()).max()))
}

/// The files that a fetch of `source@version` with `params` recorded, when the store has the object
/// of each. The record, not the URL, names them: upstream can move a file of a stored version.
fn recorded(
    store: &Store,
    source: &str,
    version: &str,
    params: &[(String, String)],
) -> Result<Option<Snapshot>, String> {
    let Some(names) = store.requested(source, version, params)? else { return Ok(None) };
    let Some(mut snapshot) = store.snapshot(source, version)? else { return Ok(None) };
    let files = names.iter().map(|name| snapshot.files.iter().find(|file| &file.name == name).cloned());
    match files.collect::<Option<Vec<_>>>() {
        Some(files) if !files.is_empty() && files.iter().all(|f| store.has(&f.sha256)) => {
            snapshot.files = files;
            Ok(Some(snapshot))
        }
        _ => Ok(None),
    }
}

/// A snapshot with the object of each file, in the order of its files.
pub struct Fetched {
    pub snapshot: Snapshot,
    pub paths: Vec<PathBuf>,
}

/// Whether `version` has the form of the source's version scheme. Every version also names a
/// path in the store: segments of letters, digits, `.`, `_`, `+` and `-`, joined by `/`, none
/// starting with `.`.
pub(crate) fn check_version(source: &Source, version: &str) -> Result<(), String> {
    let path = version.split('/').all(|segment| {
        !segment.is_empty()
            && !segment.starts_with('.')
            && segment.chars().all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
    });
    let (fits, form) = match source.version {
        VersionScheme::Date => (date::parse(version).is_some(), "a YYYY-MM-DD date"),
        VersionScheme::Digest => {
            (version.len() == 64 && version.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')), "a SHA-256 in hex")
        }
        VersionScheme::Release | VersionScheme::Commit => (path, "letters, digits, `.`, `_`, `+`, `-` and `/`"),
    };
    if fits && path {
        return Ok(());
    }
    Err(format!("source `{}`: the version `{version}` is not {form}", source.id))
}

/// The dataset of `data/archive/` that lists the source `id`, or a placeholder when none does.
fn dataset_of(root: &Path, id: &str) -> String {
    let datasets = Registry::load(root).and_then(|registry| crate::datasets::load(root, &registry));
    let found = datasets.ok().and_then(|all| all.into_iter().find(|dataset| dataset.sources.iter().any(|s| s == id)));
    found.map_or_else(|| "DATASET".to_string(), |dataset| dataset.id)
}

/// One file per URL. A URL without `{version}` or `{yymmdd}` gives only upstream's newest file: a
/// date version `V` is that file when it was last modified on or before `V`. A release or commit
/// version of such a URL is only a name, so it needs a record that pins the bytes. A file that
/// upstream gives without an `ETag` and a day comes only from the archive, which dates its bytes.
fn files(root: &Path, store: &Store, http: &Http, request: &Request) -> Result<Snapshot, String> {
    let source = request.source;
    let template = source.fetch.url.as_deref().unwrap_or_default();
    let named = names_version(template);
    let only_a_name = !named && matches!(source.version, VersionScheme::Release | VersionScheme::Commit);
    if let Some(version) = &request.version {
        check_version(source, version)?;
        if let Some(snapshot) = recorded(store, &source.id, version, &request.params)? {
            return Ok(snapshot);
        }
    } else if named || only_a_name {
        return Err(format!("source `{}` needs a version: give SOURCE@VERSION", source.id));
    }
    let urls = expand(template, request.version.as_deref(), &request.params)?;
    if source.version == VersionScheme::Digest && urls.len() > 1 {
        return Err(format!("source `{}`: a digest version names one file", source.id));
    }
    // A refresh asks upstream for its newest version.
    let archive = http.archive(source).filter(|_| !request.refresh);
    // The day of the newest file names a date version, so a file already in the store needs no download.
    let version = match &request.version {
        None if source.version == VersionScheme::Date => {
            // One retry, as a HEAD is cheap and a failure stops the whole fetch.
            let days: Result<Vec<_>, _> = urls
                .iter()
                .map(|url| match archive.and_then(|archive| archive.find(url)).and_then(|held| held.day) {
                    Some(day) => Ok(Some(day)),
                    None => {
                        let head = |url| http.head(url);
                        let head = head(url)
                            .or_else(|e| if http::not_found(&e) || http::refused(&e) { Err(e) } else { head(url) })?;
                        if head.bare() && source.keep == Keep::Archive {
                            return Err(format!(
                                "source `{}`: upstream gives no day of {}, so only the archive gives it: run `obc data archive get {}`, then fetch it without --refresh",
                                source.id,
                                http::shown(url),
                                dataset_of(root, &source.id)
                            ));
                        }
                        Ok(head.modified)
                    }
                })
                .collect();
            Some(
                days?
                    .into_iter()
                    .map(|day| day.unwrap_or_else(|| date::format(date::today())))
                    .max()
                    .unwrap_or_default(),
            )
        }
        version => version.clone(),
    };
    let modified_by = version.as_deref().filter(|_| source.version == VersionScheme::Date && !named);
    let files = urls
        .iter()
        .map(|url| get(store, http, archive, source, version.as_deref(), url, only_a_name, modified_by))
        .collect::<Result<Vec<_>, _>>()?;
    let version = version.unwrap_or_else(|| files[0].sha256.clone());
    Ok(Snapshot { source: source.id.clone(), version, files })
}

/// The file at `url` of `version`: from the store when the record of the version has it, or else
/// from the `archive` when it holds that version, or else downloaded; then added to that record.
/// `pinned_only` refuses a file that no record pins.
#[allow(clippy::too_many_arguments)]
fn get(
    store: &Store,
    http: &Http,
    archive: Option<&Archive>,
    source: &Source,
    version: Option<&str>,
    url: &str,
    pinned_only: bool,
    modified_by: Option<&str>,
) -> Result<FileRecord, String> {
    let _download = Http::lock(store, url)?;
    let known = match version {
        Some(version) => store.snapshot(&source.id, version)?.and_then(|snapshot| snapshot.file(url).cloned()),
        None => None,
    };
    if let Some(file) = known.as_ref().filter(|file| store.has(&file.sha256)) {
        return Ok(file.clone());
    }
    if pinned_only && known.is_none() {
        return Err(format!(
            "source `{}`: {url} does not name the version, and no snapshot record pins its bytes",
            source.id
        ));
    }
    let expect = Expect {
        sha256: known
            .as_ref()
            .map(|file| file.sha256.as_str())
            .or(version.filter(|_| source.version == VersionScheme::Digest)),
        modified_by,
        ..Expect::default()
    };
    let archived = match archive.and_then(|archive| archive.find(url)) {
        Some(held) => held.import(store, url, &expect)?.map(|got| (got, held.path)),
        None => None,
    };
    let (got, archive) = match archived {
        Some((got, path)) => {
            eprintln!("obc data: took {} from the archive", http::shown(url));
            (got, Some(path))
        }
        None => {
            eprintln!("obc data: fetching {}", http::shown(url));
            (http.download(store, url, &expect)?, None)
        }
    };
    let file = FileRecord {
        name: file_name(source, version, url),
        url: url.to_string(),
        size: got.size,
        sha256: got.sha256,
        retrieved: date::timestamp(date::now()),
        archive,
    };
    record(store, &source.id, version.unwrap_or(&file.sha256), std::slice::from_ref(&file))?;
    Ok(file)
}

/// The part of `url` that names its file within the source, unique in a record: for a program
/// fetcher the part after `fetch.url`; for a template, the URL from the segment of the first
/// `{name}` that a `NAME=VALUE` fills; else the last segment.
fn file_name(source: &Source, version: Option<&str>, url: &str) -> String {
    let template = source.fetch.url.as_deref().unwrap_or_default();
    let prefix = match source.fetch.kind {
        FetchKind::Dtm | FetchKind::Capture | FetchKind::ByHand => Some(template.to_string()),
        _ => template
            .match_indices('{')
            .map(|(at, _)| at)
            .find(|&at| !fixed(template[at + 1..].split('}').next().unwrap_or_default()))
            .and_then(|at| {
                expand(&template[..template[..at].rfind('/').map_or(0, |slash| slash + 1)], version, &[]).ok()
            })
            .and_then(|mut prefix| prefix.pop()),
    };
    match prefix.as_deref().and_then(|prefix| url.strip_prefix(prefix)).filter(|name| !name.is_empty()) {
        Some(name) => name.to_string(),
        None => url.rsplit('/').next().unwrap_or_default().to_string(),
    }
}

/// Add `files` to the snapshot record of the version. A version names one set of bytes, so a
/// record that has a URL with other bytes is an error; a name names one URL.
pub(crate) fn record(store: &Store, source: &str, version: &str, files: &[FileRecord]) -> Result<(), String> {
    let _lock = store.lock(&snapshot_lock(source, version))?;
    match merge(store, source, version, files)? {
        Some(snapshot) => store.put_snapshot(&snapshot),
        None => Ok(()),
    }
}

/// The lock that a writer of the record of `source@version` holds.
pub(crate) fn snapshot_lock(source: &str, version: &str) -> String {
    format!("snapshot-{source}@{version}")
}

/// The record of the version with `files` added, or `None` when it has them all already. The
/// caller holds [`snapshot_lock`].
pub(crate) fn merge(
    store: &Store,
    source: &str,
    version: &str,
    files: &[FileRecord],
) -> Result<Option<Snapshot>, String> {
    let old = store.snapshot(source, version)?;
    let absent = old.is_none();
    let mut snapshot =
        old.unwrap_or_else(|| Snapshot { source: source.into(), version: version.into(), files: Vec::new() });
    if snapshot.source != source || snapshot.version != version {
        return Err(format!("{source}@{version}: the local snapshot has another source or version"));
    }
    let before = snapshot.files.len();
    // A record can have tens of thousands of files: the files of the record by URL, and their URL by
    // name. The first file of a URL or a name counts, as in a search of the list: an older build
    // could record a name twice.
    let (mut by_url, mut by_name) = (HashMap::new(), HashMap::new());
    for (at, file) in snapshot.files.iter().enumerate() {
        by_url.entry(file.url.clone()).or_insert(at);
        by_name.entry(file.name.clone()).or_insert_with(|| file.url.clone());
    }
    for file in files {
        let old = by_url.get(&file.url).map(|&at| &snapshot.files[at]);
        if let Some(old) = old.filter(|old| old.sha256 != file.sha256) {
            return Err(format!(
                "{source}@{version}: {} now has the SHA-256 {}, but the record has {}",
                file.url, file.sha256, old.sha256
            ));
        }
        if let Some(url) = by_name.get(&file.name).filter(|url| **url != file.url) {
            // The same bytes at a new address are the recorded file: a prepared version that
            // moved from the legacy `sources/` to its home `prepared/` keeps its old record.
            let same = by_url.get(url).map(|&at| &snapshot.files[at]);
            if same.is_some_and(|same| same.sha256 == file.sha256 && same.size == file.size) {
                continue;
            }
            return Err(format!("{source}@{version}: the name {} is of {url} and {}", file.name, file.url));
        }
        if let Some(old) = old.filter(|old| old.name != file.name || old.size != file.size) {
            return Err(format!("{source}@{version}: {} has another name or size than {}", file.url, old.name));
        }
        if old.is_none() {
            by_url.insert(file.url.clone(), snapshot.files.len());
            by_name.insert(file.name.clone(), file.url.clone());
            snapshot.files.push(file.clone());
        }
    }
    Ok((absent || snapshot.files.len() > before).then_some(snapshot))
}

/// Whether a URL template names the version: `{version}`, or `{yymmdd}` for a date.
fn names_version(template: &str) -> bool {
    template.contains("{version}") || template.contains("{yymmdd}")
}

/// Whether `{name}` comes from the version, not from a `NAME=VALUE`.
fn fixed(name: &str) -> bool {
    name == "version" || name == "yymmdd"
}

/// Each `{name}` of `template`, once, in order. `{name:last}` is the last `/` segment of the value
/// of `{name}`, so it names `name`.
fn placeholders(template: &str) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    for piece in template.split('{').skip(1) {
        let name = piece.split_once('}').map_or(piece, |(name, _)| name);
        let name = name.strip_suffix(":last").unwrap_or(name);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The URL arguments of a source. Capture programs validate their own arguments.
pub(crate) fn params(source: &Source) -> Vec<&str> {
    if source.fetch.kind == FetchKind::Capture {
        return Vec::new();
    }
    let names = placeholders(source.fetch.url.as_deref().unwrap_or_default());
    names.into_iter().filter(|name| !fixed(name)).collect()
}

/// The URLs of `template` with every `{name}` filled: `{version}` from the version, `{yymmdd}`
/// from a date version, every other name from `params`.
pub(crate) fn expand(
    template: &str,
    version: Option<&str>,
    params: &[(String, String)],
) -> Result<Vec<String>, String> {
    let names = placeholders(template);
    if let Some((name, _)) = params.iter().find(|(name, _)| fixed(name) || !names.contains(&name.as_str())) {
        return Err(format!("`{name}=` names no placeholder of {template}"));
    }
    let mut urls = vec![template.to_string()];
    for name in names {
        let values: Vec<String> = match name {
            "version" => version.map(str::to_string).into_iter().collect(),
            "yymmdd" => {
                version.filter(|v| date::parse(v).is_some()).map(|v| v[2..].replace('-', "")).into_iter().collect()
            }
            _ => params.iter().filter(|(n, _)| n == name).map(|(_, value)| value.clone()).collect(),
        };
        if values.is_empty() {
            return Err(format!("{template} needs a value for `{{{name}}}`: give {name}=VALUE"));
        }
        let (placeholder, last) = (format!("{{{name}}}"), format!("{{{name}:last}}"));
        let fill = &|url: &String, value: &String| {
            url.replace(&placeholder, value).replace(&last, value.rsplit('/').next().unwrap_or_default())
        };
        urls = urls.iter().flat_map(|url| values.iter().map(move |value| fill(url, value))).collect();
    }
    Ok(urls)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn tooling_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    use crate::fetch::upstream::Upstream;
    use crate::sources::{parse_sources, Refresh};
    use crate::store::tests::Scratch;
    use crate::store::{hash_file, sha256_hex};
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::os::unix::fs::MetadataExt;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    /// The headers of each request the test server saw, in order.
    pub(crate) type Log = Arc<Mutex<Vec<Vec<(String, String)>>>>;

    /// What the test server answers: the status, the headers, the body it sends, and a
    /// `Content-Length` that may promise more than it sends.
    pub(crate) struct Reply {
        pub(crate) status: u16,
        pub(crate) headers: Vec<(&'static str, String)>,
        body: Vec<u8>,
        length: usize,
    }

    /// An HTTP/1.1 server on 127.0.0.1 that logs the headers of each request and answers with
    /// `reply`. It runs until the test process ends.
    pub(crate) fn serve(reply: impl Fn(usize, &[(String, String)]) -> Reply + Send + 'static) -> (String, Log) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/data/file.bin", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&log);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let mut request_line = line.split_whitespace();
                let method = request_line.next().unwrap_or_default().to_string();
                let path = request_line.next().unwrap_or_default().to_string();
                let mut headers = vec![(":method".to_string(), method), (":path".to_string(), path)];
                loop {
                    line.clear();
                    reader.read_line(&mut line).unwrap();
                    match line.trim_end().split_once(':') {
                        Some((name, value)) => headers.push((name.to_ascii_lowercase(), value.trim().to_string())),
                        None => break,
                    }
                }
                let index = {
                    let mut log = seen.lock().unwrap();
                    log.push(headers.clone());
                    log.len() - 1
                };
                let reply = reply(index, &headers);
                let mut head =
                    format!("HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n", reply.status, reply.length);
                for (name, value) in &reply.headers {
                    head += &format!("{name}: {value}\r\n");
                }
                let _ = stream.write_all(format!("{head}\r\n").as_bytes());
                let _ = stream.write_all(&reply.body);
            }
        });
        (url, log)
    }

    pub(crate) fn whole(body: &[u8]) -> Reply {
        let headers = vec![("ETag", "\"v1\"".to_string()), ("Last-Modified", "Mon, 05 Oct 2026 03:43:59 GMT".into())];
        Reply { status: 200, headers, body: body.to_vec(), length: body.len() }
    }

    pub(crate) fn source(url: &str, version: &str) -> Source {
        let text = format!(
            "[[source]]\nid = \"land\"\nkind = \"data\"\nfetch = {{ kind = \"http\", url = \"https://example.org/x\" }}\n\
             version = \"{version}\"\nrefresh = \"manual\"\nkeep = \"store\"\nredistribute = true\n"
        );
        let mut source = parse_sources(&text).unwrap().remove(0);
        source.fetch.url = Some(url.to_string());
        source
    }

    /// A source of `kind`, with its URL at the test server.
    fn located(kind: FetchKind, url: &str) -> Source {
        let mut source = source(url, "date");
        source.fetch.kind = kind;
        source
    }

    pub(crate) fn not_found() -> Reply {
        Reply { status: 404, headers: vec![], body: vec![], length: 0 }
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers.iter().find(|(n, _)| n == name).map(|(_, value)| value.as_str())
    }

    pub(crate) fn quick() -> Http {
        Http::with_backoff(Duration::ZERO)
    }

    #[test]
    fn an_interrupted_fetch_resumes_from_the_part_file() {
        let body: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let served = body.clone();
        let (url, log) = serve(move |index, _| match index {
            // The connection closes after 40 000 of the promised bytes.
            0 => Reply { body: served[..40_000].to_vec(), ..whole(&served) },
            _ => {
                let mut reply = whole(&served[40_000..]);
                reply.status = 206;
                reply.headers.push(("Content-Range", "bytes 40000-99999/100000".into()));
                reply
            }
        });
        let scratch = Scratch::new("resume");
        let store = Store::at(&scratch.0);
        let land = source(&url, "date");
        let request = Request { refresh: false, source: &land, version: Some("2026-10-05".into()), params: vec![] };
        let snapshot = fetch(&tooling_root(), &store, &quick(), &request).unwrap();
        let log = log.lock().unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!((header(&log[1], "range"), header(&log[1], "if-range")), (Some("bytes=40000-"), Some("\"v1\"")));
        let file = &snapshot.files[0];
        assert_eq!((file.sha256.as_str(), file.size), (sha256_hex(&body).as_str(), 100_000));
        assert_eq!(hash_file(&store.object(&file.sha256)).unwrap().0, file.sha256);
        assert_eq!(store.snapshot("land", "2026-10-05").unwrap().as_ref(), Some(&snapshot));
    }

    #[test]
    fn a_partial_brotli_object_restarts_and_checks_its_decoded_digest() {
        use std::io::Read;
        let raw = b"map cell".repeat(8192);
        let mut wire = Vec::new();
        brotli::CompressorReader::new(raw.as_slice(), 4096, 11, 22).read_to_end(&mut wire).unwrap();
        let (url, requests) = serve(move |index, _| {
            let mut reply = whole(&wire);
            reply.headers.push(("Content-Encoding", "br".into()));
            if index == 0 {
                reply.status = 206;
                reply.headers.push(("Content-Range", format!("bytes 5-{}/{}", wire.len() - 1, wire.len())));
                reply.body.drain(..5);
                reply.length -= 5;
            }
            reply
        });
        let scratch = Scratch::new("encoded");
        let store = Store::at(&scratch.0);
        let part = store.partial(&format!("{}.part", http::key(&url)));
        std::fs::create_dir_all(part.parent().unwrap()).unwrap();
        std::fs::write(&part, &raw[..5]).unwrap();
        let digest = sha256_hex(&raw);
        let expect = Expect { sha256: Some(&digest), brotli: true, ..Default::default() };
        let object = quick().download(&store, &url, &expect).unwrap();
        assert_eq!(std::fs::read(object.object).unwrap(), raw);
        {
            let log = requests.lock().unwrap();
            assert_eq!(log.len(), 2);
            assert_eq!(header(&log[0], "range"), Some("bytes=5-"));
            assert_eq!(header(&log[1], "range"), None);
            assert_eq!(header(&log[1], "accept-encoding"), Some("br"));
        }
        let wrong = "0".repeat(64);
        let err = quick().download(&store, &url, &Expect { sha256: Some(&wrong), ..expect }).unwrap_err();
        assert!(err.contains("SHA-256"), "{err}");
        assert!(!store.object(&wrong).exists());
    }

    #[test]
    fn a_stop_ends_a_retry_wait() {
        let (url, log) =
            serve(|_, _| Reply { status: 503, headers: vec![("Retry-After", "30".into())], ..not_found() });
        let scratch = Scratch::new("stop-wait");
        // The stop flag is process-wide; nextest runs each test in its own process.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            http::stop();
        });
        let start = std::time::Instant::now();
        let error = quick().download_to(&scratch.0.join("file.bin"), &url, &Expect::default()).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(5), "the wait ends at the stop: {:?}", start.elapsed());
        assert!(error.contains("the run stopped"), "{error}");
        assert_eq!(log.lock().unwrap().len(), 1, "the stop came during the wait after the first try");
    }

    #[test]
    fn a_refusal_is_never_asked_again() {
        let (url, log) = serve(|_, _| Reply { status: 429, ..not_found() });
        let error = quick().head(&url).unwrap_err();
        assert!(http::refused(&error) && error.contains("127.0.0.1"), "it names the host: {error}");
        let scratch = Scratch::new("refused");
        let error = quick().download_to(&scratch.0.join("file.bin"), &url, &Expect::default()).unwrap_err();
        assert!(http::refused(&error), "{error}");
        assert_eq!(log.lock().unwrap().len(), 2, "one HEAD, one GET");
    }

    #[test]
    fn a_host_that_asks_for_a_long_wait_gets_no_second_request() {
        let (url, log) =
            serve(|_, _| Reply { status: 503, headers: vec![("Retry-After", "3600".into())], ..not_found() });
        let client = quick();
        assert!(client.text(&url, "text/plain").unwrap_err().ends_with("HTTP 503"));
        let error = client.text(&url, "text/plain").unwrap_err();
        assert!(http::outage(&error) && error.contains("asked to wait"), "{error}");
        assert_eq!(log.lock().unwrap().len(), 1);
    }

    #[test]
    fn archive_authorization_stays_on_its_configured_origin() {
        let (url, log) = serve(|_, _| whole(b"ok"));
        let origin = url.split("/data/").next().unwrap();
        let client = quick().with_bearer(origin, "private-token".into());
        client.text(&url, "text/plain").unwrap();
        assert_eq!(header(&log.lock().unwrap()[0], "authorization"), Some("Bearer private-token"));
        let (elsewhere, seen) = serve(|_, _| whole(b"elsewhere"));
        client.text(&elsewhere, "text/plain").unwrap();
        assert!(header(&seen.lock().unwrap()[0], "authorization").is_none());
    }

    #[test]
    fn a_pinned_or_sized_download_can_verify_the_bytes_when_get_omits_the_listed_day() {
        let scratch = Scratch::new("pinned-undated");
        let (url, _) = serve(|_, _| {
            let mut reply = whole(b"raster");
            reply.headers.clear();
            reply
        });
        let path = scratch.0.join("raster");
        let date_only = Expect { modified_by: Some("2000-01-01"), ..Expect::default() };
        assert!(quick().download_to(&path, &url, &date_only).unwrap_err().contains("after the version"));
        let wrong = Expect { sha256: Some("wrong"), ..date_only };
        assert!(quick().download_to(&path, &url, &wrong).unwrap_err().contains("SHA-256"));
        let digest = sha256_hex(b"raster");
        let pinned = Expect { sha256: Some(&digest), ..date_only };
        assert_eq!(quick().download_to(&path, &url, &pinned).unwrap().sha256, digest);
        let sized = Expect { bytes: Some(6), ..date_only };
        assert_eq!(quick().download_to(&scratch.0.join("sized"), &url, &sized).unwrap().sha256, digest);
        let resized = Expect { bytes: Some(5), ..date_only };
        assert!(quick().download_to(&scratch.0.join("resized"), &url, &resized).unwrap_err().contains("size changed"));
    }

    #[test]
    fn an_archive_resumes_a_stopped_run_and_enforces_its_reviewed_identity() {
        let scratch = Scratch::new("archive-download");
        let path = scratch.0.join("wiki.json.gz");
        let (url, log) = serve(|_, _| {
            let mut reply = whole(b"def");
            reply.status = 206;
            reply.headers.push(("Content-Range", "bytes 3-5/6".into()));
            reply
        });
        std::fs::write(path.with_extension("part"), b"abc").unwrap();
        std::fs::write(path.with_extension("validator"), b"\"v1\"").unwrap();
        let expect = Expect { etag: Some("\"v1\""), bytes: Some(6), ..Expect::default() };
        let result = quick().download_to(&path, &url, &expect).unwrap();
        assert_eq!(std::fs::read(&result.object).unwrap(), b"abcdef");
        assert_eq!(result.sha256, sha256_hex(b"abcdef"));
        assert!(!path.with_extension("part").exists());
        assert_eq!(header(&log.lock().unwrap()[0], "range"), Some("bytes=3-"));
        assert_eq!(header(&log.lock().unwrap()[0], "if-match"), Some("\"v1\""));
        quick().download_to(&path, &url, &expect).unwrap();
        assert_eq!(log.lock().unwrap().len(), 1, "a completed archive is not downloaded again");
        let wrong_digest = Expect { sha256: Some("wrong"), ..expect };
        assert!(quick().download_to(&path, &url, &wrong_digest).unwrap_err().contains("SHA-256"));

        let changed = scratch.0.join("changed.gz");
        let (url, _) = serve(|_, _| whole(b"abcdef"));
        let wrong_identity = Expect { etag: Some("\"different\""), ..expect };
        assert!(quick().download_to(&changed, &url, &wrong_identity).unwrap_err().contains("changed since review"));
        assert!(!changed.exists());
        let wrong_size = Expect { bytes: Some(5), ..expect };
        assert!(quick().download_to(&changed, &url, &wrong_size).unwrap_err().contains("size changed"));
        assert!(!changed.exists());
    }

    #[test]
    fn a_whole_answer_to_a_resume_replaces_the_part_file() {
        let old: Vec<u8> = vec![1; 100_000];
        let new: Vec<u8> = vec![2; 60_000];
        let served = new.clone();
        let (url, _log) = serve(move |index, _| match index {
            0 => Reply { body: old[..40_000].to_vec(), ..whole(&old) },
            // Upstream changed between the tries, so If-Range gets the whole new file.
            _ => {
                let headers =
                    vec![("ETag", "\"v2\"".into()), ("Last-Modified", "Mon, 05 Oct 2026 09:12:00 GMT".into())];
                Reply { headers, ..whole(&served) }
            }
        });
        let scratch = Scratch::new("restart");
        let store = Store::at(&scratch.0);
        let land = source(&url, "date");
        let request = Request { refresh: false, source: &land, version: Some("2026-10-05".into()), params: vec![] };
        let file = fetch(&tooling_root(), &store, &quick(), &request).unwrap().files.remove(0);
        assert_eq!((file.sha256, file.size), (sha256_hex(&new), 60_000));
    }

    #[test]
    fn a_wrong_digest_fails_and_leaves_no_object() {
        let (url, _log) = serve(|_, _| whole(b"tampered"));
        let scratch = Scratch::new("digest");
        let store = Store::at(&scratch.0);
        let pgf = source(&url, "digest");
        let want = sha256_hex(b"expected");
        let request = Request { refresh: false, source: &pgf, version: Some(want), params: vec![] };
        let err = fetch(&tooling_root(), &store, &quick(), &request).unwrap_err();
        assert!(err.contains("SHA-256"), "{err}");
        let left: Vec<_> = walk(&scratch.0).into_iter().filter(|p| !p.starts_with(scratch.0.join("locks"))).collect();
        assert!(left.is_empty(), "no object, part or snapshot stays: {left:?}");
    }

    #[test]
    fn a_fetched_version_comes_from_the_store() {
        let (url, log) = serve(|_, _| whole(b"tile bytes"));
        let scratch = Scratch::new("hit");
        let store = Store::at(&scratch.0);
        let named = source(&url.replace("file.bin", "{version}.bin"), "release");
        let request = Request { refresh: false, source: &named, version: Some("v1".into()), params: vec![] };
        let first = fetch(&tooling_root(), &store, &quick(), &request).unwrap();
        assert_eq!(fetch(&tooling_root(), &store, &quick(), &request).unwrap(), first);
        assert_eq!(log.lock().unwrap().len(), 1, "the second fetch asks upstream nothing");
        // Without a version, one HEAD names the date version, and the store has it.
        let land = source(&url, "date");
        let newest = Request { refresh: false, source: &land, version: None, params: vec![] };
        let dated = fetch(&tooling_root(), &store, &quick(), &newest).unwrap();
        assert_eq!(dated.version, "2026-10-05");
        assert_eq!(fetch(&tooling_root(), &store, &quick(), &newest).unwrap(), dated);
        assert_eq!(log.lock().unwrap().len(), 4, "HEAD and GET, then HEAD only");
    }

    #[test]
    fn a_release_version_of_a_url_that_names_none_is_refused() {
        let (url, log) = serve(|_, _| whole(b"today's bytes"));
        let scratch = Scratch::new("name");
        let store = Store::at(&scratch.0);
        let natural_earth = source(&url, "release");
        let request = Request { refresh: false, source: &natural_earth, version: Some("5.1.2".into()), params: vec![] };
        let err = fetch(&tooling_root(), &store, &quick(), &request).unwrap_err();
        assert!(err.contains("no snapshot record pins its bytes"), "{err}");
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn an_upstream_check_is_kept_for_an_hour() {
        let (url, log) = serve(|_, _| whole(b""));
        let scratch = Scratch::new("upstream");
        let store = Store::at(&scratch.0);
        let land = source(&url, "date");
        let newest = Upstream::Newest("2026-10-05".into());
        assert_eq!(upstream::newest(&store, &quick(), &land, upstream::CACHE), newest);
        assert_eq!(upstream::newest(&store, &quick(), &land, upstream::CACHE), newest);
        assert_eq!(log.lock().unwrap().len(), 1);
        assert_eq!(upstream::newest(&store, &quick(), &land, 0), newest);
        assert_eq!(log.lock().unwrap().len(), 2, "an older answer than asked for is checked again");
    }

    #[test]
    fn request_checks_normalize_params_and_keep_success_history_after_failure() {
        let (url, log) = serve(|index, headers| {
            if index >= 2 {
                return not_found();
            }
            let mut reply = whole(b"");
            let day = if header(headers, ":path").unwrap().contains("/a/") {
                "Mon, 05 Oct 2026 03:43:59 GMT"
            } else {
                "Sun, 04 Oct 2026 03:43:59 GMT"
            };
            reply.headers = vec![("Last-Modified", day.into())];
            reply
        });
        let scratch = Scratch::new("upstream-requests");
        let store = Store::at(&scratch.0);
        let mut land = source(&url.replace("data/file.bin", "{area}/{file}"), "date");
        let a = vec![("file".into(), "outline".into()), ("area".into(), "a".into())];
        let b = vec![("area".into(), "b".into()), ("file".into(), "outline".into())];
        let first = upstream::observe(&store, &quick(), &land, &a, upstream::CACHE, 100);
        assert_eq!(first.result, Upstream::Newest("2026-10-05".into()));
        assert_eq!(
            upstream::observe(&store, &quick(), &land, &b, upstream::CACHE, 100).result,
            Upstream::Newest("2026-10-04".into())
        );
        let reversed = a.iter().rev().cloned().collect::<Vec<_>>();
        land.refresh = Refresh::Days(7);
        assert_eq!(
            upstream::observe(&store, &quick(), &land, &reversed, upstream::CACHE, 3699),
            first,
            "normalized requests share a check; policy edits do not change acquisition"
        );
        assert_eq!(log.lock().unwrap().len(), 2);
        let failed = upstream::observe(&store, &quick(), &land, &a, upstream::CACHE, 3700);
        assert!(matches!(failed.result, Upstream::Failed(_)));
        assert_eq!(failed.checked_at, Some(3700));
        assert_eq!(failed.last_success, first.last_success);
        assert_eq!(upstream::observe(&store, &quick(), &land, &a, upstream::CACHE, 3701), failed);
        let count = log.lock().unwrap().len();
        land.fetch.url = Some(url.replace("data/file.bin", "changed/{area}/{file}"));
        let changed = upstream::observe(&store, &quick(), &land, &a, upstream::CACHE, 3701);
        assert!(matches!(changed.result, Upstream::Failed(_)));
        assert_eq!(changed.last_success, None, "a changed acquisition descriptor invalidates old evidence");
        assert!(log.lock().unwrap().len() > count);
        let count = log.lock().unwrap().len();
        land.fetch.kind = FetchKind::Glo30;
        let changed_kind = upstream::observe(&store, &quick(), &land, &a, upstream::CACHE, 3702);
        assert_eq!(changed_kind.checked_at, Some(3702));
        assert!(log.lock().unwrap().len() > count, "fetch kind changes invalidate the same rendered probe");
        land.fetch.kind = FetchKind::Capture;
        let capture = upstream::observe(&store, &quick(), &land, &a, 0, 4000);
        assert_eq!((capture.result, capture.checked_at, capture.last_success), (Upstream::Capture, None, None));
    }

    #[test]
    fn a_newest_only_url_refuses_an_older_date_version() {
        let (url, log) = serve(|_, _| whole(b"polygons"));
        let scratch = Scratch::new("older");
        let store = Store::at(&scratch.0);
        let land = source(&url, "date");
        let request = Request { refresh: false, source: &land, version: Some("2026-08-05".into()), params: vec![] };
        let err = fetch(&tooling_root(), &store, &quick(), &request).unwrap_err();
        assert!(err.contains("changed on 2026-10-05"), "{err}");
        assert_eq!(log.lock().unwrap().len(), 1, "it does not retry");
    }

    #[test]
    fn placeholders_take_the_version_and_one_url_per_value() {
        let params =
            |pairs: &[(&str, &str)]| pairs.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect::<Vec<_>>();
        let urls =
            expand("https://h/{tile}/{tile}-{version}.tif", Some("v1"), &params(&[("tile", "a"), ("tile", "b")]));
        assert_eq!(urls.unwrap(), ["https://h/a/a-v1.tif", "https://h/b/b-v1.tif"]);
        let areas = params(&[("area", "europe/monaco"), ("area", "europe/germany/saarland")]);
        assert_eq!(
            expand("https://h/{area}/{area:last}.poly", None, &areas).unwrap(),
            ["https://h/europe/monaco/monaco.poly", "https://h/europe/germany/saarland/saarland.poly"]
        );
        assert!(expand("https://h/{area}.poly", None, &[]).unwrap_err().contains("area=VALUE"));
        assert!(expand("https://h/x", None, &params(&[("tile", "a")])).unwrap_err().contains("names no placeholder"));
        assert_eq!(expand("https://h/p-{yymmdd}.pbf", Some("2026-09-28"), &[]).unwrap(), ["https://h/p-260928.pbf"]);
    }

    #[test]
    fn a_file_is_named_by_the_part_of_its_url_within_the_source() {
        use FetchKind::*;
        for (kind, template, version, url, name) in [
            (Http, "https://h/terrarium/{z}/{x}/{y}.png", None, "https://h/terrarium/8/1/2.png", "8/1/2.png"),
            (
                Http,
                "https://h/G-{version}/H-{version}_{tile}.tif",
                Some("v1"),
                "https://h/G-v1/H-v1_10N.tif",
                "H-v1_10N.tif",
            ),
            (
                Http,
                "https://h/pbf/planet-{yymmdd}.osm.pbf",
                Some("2026-09-28"),
                "https://h/pbf/planet-260928.osm.pbf",
                "planet-260928.osm.pbf",
            ),
            (
                Geofabrik,
                "https://h/{area}/{area:last}-{yymmdd}.osm.pbf",
                Some("2026-10-03"),
                "https://h/europe/monaco/monaco-261003.osm.pbf",
                "europe/monaco/monaco-261003.osm.pbf",
            ),
            (
                Dtm,
                "https://h/wcs",
                Some("2026-10-03"),
                "https://h/wcs#bbox=1,2,3,4/sub/a.tif",
                "#bbox=1,2,3,4/sub/a.tif",
            ),
        ] {
            assert_eq!(file_name(&located(kind, template), version, url), name, "{template}");
        }
        let scratch = Scratch::new("names");
        let store = Store::at(&scratch.0);
        let file = |url: &str, sha256: &str| FileRecord {
            name: "a.tif".into(),
            url: url.into(),
            size: 1,
            sha256: sha256.into(),
            retrieved: String::new(),
            archive: None,
        };
        record(&store, "land", "v1", &[file("https://h/1/a.tif", "aa")]).unwrap();
        let err = record(&store, "land", "v1", &[file("https://h/2/a.tif", "bb")]).unwrap_err();
        assert!(err.contains("the name a.tif is of https://h/1/a.tif and https://h/2/a.tif"), "{err}");
        // The same bytes at a new address are the recorded file.
        record(&store, "land", "v1", &[file("https://h/2/a.tif", "aa")]).unwrap();
        assert_eq!(store.snapshot("land", "v1").unwrap().unwrap().files, vec![file("https://h/1/a.tif", "aa")]);

        // An older build could record a name twice: the first file of the name counts.
        let files = vec![file("https://h/1/a.tif", "aa"), file("https://h/2/a.tif", "bb")];
        store.put_snapshot(&Snapshot { source: "land".into(), version: "v2".into(), files }).unwrap();
        let err = record(&store, "land", "v2", &[file("https://h/2/a.tif", "bb")]).unwrap_err();
        assert!(err.contains("the name a.tif is of https://h/1/a.tif and https://h/2/a.tif"), "{err}");
    }

    #[test]
    fn a_latest_redirect_names_the_newest_day() {
        let (url, log) = serve(|_, _| Reply {
            status: 302,
            headers: vec![("Location", "/pbf/planet-260928.osm.pbf".into())],
            body: vec![],
            length: 0,
        });
        let scratch = Scratch::new("latest");
        let store = Store::at(&scratch.0);
        let planet = source(&url.replace("data/file.bin", "pbf/planet-{yymmdd}.osm.pbf"), "date");
        assert_eq!(upstream::newest(&store, &quick(), &planet, 0), Upstream::Newest("2026-09-28".into()));
        assert_eq!(header(&log.lock().unwrap()[0], ":path"), Some("/pbf/planet-latest.osm.pbf"));
    }

    #[test]
    fn a_geofabrik_extract_is_the_file_of_the_day_of_its_data() {
        let (url, log) = serve(|_, headers| match header(headers, ":path").unwrap_or_default() {
            "/europe/monaco/updates/state.txt" => whole(b"sequenceNumber=4928\ntimestamp=2026-10-03T20\\:20\\:50Z\n"),
            "/europe/monaco/monaco-261003.osm.pbf" => whole(b"monaco"),
            _ => not_found(),
        });
        let scratch = Scratch::new("geofabrik");
        let store = Store::at(&scratch.0);
        let extracts =
            located(FetchKind::Geofabrik, &url.replace("data/file.bin", "{area}/{area:last}-{yymmdd}.osm.pbf"));
        let area = vec![("area".to_string(), "europe/monaco".to_string())];
        let newest = Request { refresh: false, source: &extracts, version: None, params: area.clone() };
        let snapshot = fetch(&tooling_root(), &store, &quick(), &newest).unwrap();
        assert_eq!(
            (snapshot.version.as_str(), snapshot.files[0].name.as_str()),
            ("2026-10-03", "europe/monaco/monaco-261003.osm.pbf")
        );
        // Last-Modified is two days after the data, which a dated file does not ask.
        assert_eq!(log.lock().unwrap().len(), 2);
        // The request record names the files of a stored version, also after upstream moved them.
        let moved = located(FetchKind::Geofabrik, &url.replace("data/file.bin", "moved/{area}-{yymmdd}.osm.pbf"));
        let stored =
            Request { refresh: false, source: &moved, version: Some("2026-10-03".into()), params: area.clone() };
        let snapshot = fetch(&tooling_root(), &store, &quick(), &stored).unwrap();
        assert_eq!(snapshot.files[0].name, "europe/monaco/monaco-261003.osm.pbf");
        assert_eq!(log.lock().unwrap().len(), 2);
        let gone = Request { refresh: false, source: &extracts, version: Some("2026-08-15".into()), params: area };
        assert!(fetch(&tooling_root(), &store, &quick(), &gone).unwrap_err().contains("first of each month"));
    }

    /// The device maps ask only for tiles that the GLO-30 tile list names, so a 404 is an error.
    #[test]
    fn a_glo30_tile_that_answers_404_fails_the_fetch() {
        let (url, _) = serve(|_, headers| match header(headers, ":path").unwrap_or_default() {
            "/N43E007.tif" => whole(b"land"),
            _ => not_found(),
        });
        let scratch = Scratch::new("glo30-404");
        let store = Store::at(&scratch.0);
        let glo30 = located(FetchKind::Glo30, &url.replace("data/file.bin", "{tile}.tif"));
        let params = vec![("tile".to_string(), "N43E007".to_string()), ("tile".to_string(), "N43E008".to_string())];
        let request = Request { refresh: false, source: &glo30, version: Some("2026-10-05".into()), params };
        assert!(http::not_found(&fetch(&tooling_root(), &store, &quick(), &request).unwrap_err()));
    }

    #[test]
    fn a_head_refused_with_403_reads_the_headers_of_a_get() {
        let (url, _) = serve(|_, headers| match header(headers, ":path") {
            Some("/data/file.bin") => {
                Reply { status: 302, headers: vec![("Location", "/signed".into())], ..not_found() }
            }
            Some("/signed") if header(headers, ":method") == Some("GET") => whole(b"map"),
            Some("/signed") => Reply { status: 403, ..not_found() },
            _ => not_found(),
        });
        let head = quick().head(&url).unwrap();
        assert_eq!((head.bytes, head.etag.as_deref()), (Some(3), Some("\"v1\"")));

        let (url, _) = serve(|_, headers| match header(headers, ":method") {
            Some("GET") => whole(b"map"),
            _ => Reply { status: 403, ..not_found() },
        });
        assert_eq!(quick().head(&url).unwrap().bytes, Some(3));

        let (url, log) = serve(|_, _| Reply { status: 403, ..not_found() });
        assert!(quick().head(&url).unwrap_err().contains("GET"));
        assert_eq!(log.lock().unwrap().len(), 2, "HEAD, then GET");
    }

    /// A request that gets no connection is unreachable; an answer, also a 500, is not.
    #[test]
    fn an_answer_is_not_unreachable() {
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x", closed.local_addr().unwrap());
        drop(closed);
        assert!(http::unreachable(&quick().head(&url).unwrap_err()));
        let (url, _) = serve(|_, _| Reply { status: 500, headers: vec![], body: vec![], length: 0 });
        let error = quick().head(&url).unwrap_err();
        assert!(!http::unreachable(&error) && !http::not_found(&error), "{error}");
        assert!(http::outage(&error), "a server error is an outage: {error}");
        assert!(!http::outage("GET https://h/x: HTTP 403") && !http::outage("partial/x: No space left on device"));
    }

    /// The dated file of the newest day can come after its `state.txt`. Offline, the newest stored
    /// file of the request serves.
    #[test]
    fn a_new_day_without_its_extract_takes_the_day_before() {
        let (url, _) = serve(|_, headers| match header(headers, ":path").unwrap_or_default() {
            "/europe/monaco/updates/state.txt" => whole(b"sequenceNumber=4929\ntimestamp=2026-10-04T20\\:20\\:50Z\n"),
            "/europe/monaco/monaco-261003.osm.pbf" => whole(b"monaco"),
            _ => not_found(),
        });
        let scratch = Scratch::new("geofabrik-day-before");
        let store = Store::at(&scratch.0);
        let extracts =
            located(FetchKind::Geofabrik, &url.replace("data/file.bin", "{area}/{area:last}-{yymmdd}.osm.pbf"));
        let area = vec![("area".to_string(), "europe/monaco".to_string())];
        let newest = Request { refresh: false, source: &extracts, version: None, params: area.clone() };
        assert_eq!(fetch(&tooling_root(), &store, &quick(), &newest).unwrap().version, "2026-10-03");

        let stored = newest_stored(&store, "land", &area).unwrap().unwrap();
        assert_eq!((stored.version.as_str(), stored.files.len()), ("2026-10-03", 1));
        let other = vec![("area".to_string(), "europe/andorra".to_string())];
        assert!(newest_stored(&store, "land", &other).unwrap().is_none(), "another request has no stored file");
    }

    #[cfg(unix)]
    #[test]
    fn a_conflict_in_one_record_of_a_capture_writes_none() {
        let scratch = Scratch::new("capture-conflict");
        let store = Store::at(&scratch.0);
        let land = Source { refresh: Refresh::Days(90), ..located(FetchKind::Capture, "https://example.org/land") };
        let mut sea = land.clone();
        (sea.id, sea.fetch.url) = ("sea".into(), Some("https://example.org/sea".into()));
        let version = date::format(date::today());
        let url = "https://example.org/sea#q=1/recipe.json".to_string();
        let old = FileRecord {
            name: "#q=1/recipe.json".into(),
            url,
            size: 1,
            sha256: sha256_hex(b"other"),
            retrieved: date::timestamp(date::now()),
            archive: None,
        };
        let held = Snapshot { source: "sea".into(), version: version.clone(), files: vec![old] };
        store.put_snapshot(&held).unwrap();
        let today = Request { refresh: false, source: &land, version: None, params: vec![] };
        let err = capture::capture(
            &store,
            &today,
            "q=1",
            &[&land, &sea],
            |_| &[0, 1],
            false,
            None,
            |_, out| {
                let mut command = std::process::Command::new("sh");
                command.args(["-c", "echo r > \"$1/recipe.json\"", "sh"]).arg(out);
                Ok(command)
            },
        )
        .unwrap_err();
        assert!(err.contains("sea@"), "{err}");
        assert_eq!(store.snapshot("land", &version).unwrap(), None);
        assert_eq!(store.snapshot("sea", &version).unwrap(), Some(held));
    }

    #[cfg(unix)]
    #[test]
    fn a_capture_is_split_into_records_and_another_day_comes_only_from_the_store() {
        let scratch = Scratch::new("capture");
        let store = Store::at(&scratch.0);
        let land = Source { refresh: Refresh::Days(90), ..located(FetchKind::Capture, "https://example.org/land") };
        let mut sea = land.clone();
        (sea.id, sea.fetch.url) = ("sea".into(), Some("https://example.org/sea".into()));
        let sources = [&land, &sea];
        let owner = |path: &str| -> &'static [usize] {
            match path {
                "recipe.json" => &[0, 1],
                _ if path.starts_with("articles/") => &[1],
                _ => &[0],
            }
        };
        let today = Request { refresh: false, source: &land, version: None, params: vec![] };
        let run = |request: &Request, script: &'static str| {
            capture::capture(&store, request, "q=1", &sources, owner, false, None, move |work, out| {
                let mut command = std::process::Command::new("sh");
                command.args(["-c", script, "sh"]).arg(work).arg(out);
                Ok(command)
            })
        };
        let err = run(&today, "echo part > \"$1/a.zip\"; exit 3").unwrap_err();
        assert!(err.contains("failed"), "{err}");
        let version = date::format(date::today());
        assert_eq!(store.snapshot("land", &version).unwrap(), None, "a failed run records nothing");
        // The next run finds what the failed one kept.
        let writes = "test -f \"$1/a.zip\" && mkdir \"$2/sub\" \"$2/articles\" && echo raster > \"$2/sub/a.tif\" \
                      && echo crs > \"$2/sub/a.prj\" && echo text > \"$2/articles/x.json\" && echo r > \"$2/recipe.json\" \
                      && touch \"$2/sub/b.tif.part\" \"$2/c.tmp\" \"$2/.chunk-1\"";
        let snapshot = run(&today, writes).unwrap();
        let urls: Vec<_> = snapshot.files.iter().map(|file| file.url.as_str()).collect();
        let land_urls =
            ["recipe.json", "sub/a.prj", "sub/a.tif"].map(|path| format!("https://example.org/land#q=1/{path}"));
        assert_eq!(urls, land_urls, "a temporary file is no data");
        assert_eq!(snapshot.files[2].sha256, sha256_hex(b"raster\n"));
        assert!(store.object(&snapshot.files[2].sha256).is_file());
        let staging = store.root().join("partial").read_dir().unwrap();
        assert!(!staging.into_iter().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with("capture-")));
        let article = Request { refresh: false, source: &sea, version: None, params: vec![] };
        let articles = run(&article, "exit 1").unwrap();
        let names: Vec<_> = articles.files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["#q=1/articles/x.json", "#q=1/recipe.json"], "the recipe links the records");
        assert_eq!(run(&today, "exit 1").unwrap(), snapshot);
        let pinned = Request { refresh: false, version: Some(version), ..today };
        assert_eq!(run(&pinned, "exit 1").unwrap(), snapshot);
        let yesterday = Request { refresh: false, version: Some(date::format(date::today() - 1)), ..pinned };
        assert!(run(&yesterday, "exit 1").unwrap_err().contains("today's data"));

        // A run that writes no file is a fetch without files where the caller allows one, and the
        // record of the request that `fetch` writes serves it on another day.
        let boxed =
            Request { refresh: false, source: &land, version: None, params: vec![("bbox".into(), "1,2,3,4".into())] };
        let nothing = |request: &Request, empty| {
            capture::capture(&store, request, "q=2", &sources, owner, empty, None, |_, _| {
                Ok(std::process::Command::new("true"))
            })
        };
        assert!(nothing(&boxed, false).unwrap_err().contains("has no file"));
        assert_eq!(nothing(&boxed, true).unwrap().files, []);
        let day = date::format(date::today() - 1);
        let requested = Requested { version: day.clone(), params: boxed.params.clone(), files: Vec::new() };
        store.put_requested("land", &requested).unwrap();
        assert_eq!(nothing(&Request { refresh: false, version: Some(day), ..boxed }, true).unwrap().files, []);
    }

    #[test]
    fn a_ground_capture_refuses_a_digest_that_its_entry_lacks_and_an_archived_map_that_the_archive_lacks() {
        let scratch = Scratch::new("ground-digest");
        let store = Store::at(scratch.0.join("store"));
        let root = scratch.0.join("repository");
        let mut map = located(FetchKind::Capture, "https://example.org/map.zip");
        map.id = "map".into();
        let entry = r#"{"source": "map", "protocol": "archive-features", "layer": "a", "field": "F"}"#;
        std::fs::create_dir_all(root.join("data/trailview")).unwrap();
        let ground = format!(r#"{{"material": {{"sources": [{entry}]}}, "lithology": {{"sources": []}}}}"#);
        std::fs::write(root.join("data/trailview/ground.json"), ground).unwrap();
        let request = |digest: &str| {
            let params = vec![("bbox".into(), "7,46,8,47".into()), ("ground".into(), digest.into())];
            Request { refresh: false, source: &map, version: None, params }
        };
        let err = capture::run(&root, &store, None, &request("000000000000")).unwrap_err();
        assert!(err.contains("is not the digest of its entry"), "{err}");
        let digest = crate::ground::Ground::load(&root).unwrap().entry("map").unwrap().capture_digest();
        let archive = Archive::new(vec![scratch.0.join("archive")]);
        for archive in [None, Some(&archive)] {
            let err = capture::run(&root, &store, archive, &request(&digest)).unwrap_err();
            assert!(err.contains("reads https://example.org/map.zip from the archive"), "{err}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_manual_capture_resumes_a_failed_run_and_joins_only_a_started_version() {
        let scratch = Scratch::new("manual-capture");
        let store = Store::at(&scratch.0);
        let model = located(FetchKind::Dtm, "https://example.org/model");
        let run = |query: &str, version: Option<&str>, script: &'static str| {
            let request = Request { refresh: false, source: &model, version: version.map(Into::into), params: vec![] };
            capture::capture(
                &store,
                &request,
                query,
                &[&model],
                |_| &[0],
                true,
                None,
                |work, out| {
                    let mut command = std::process::Command::new("sh");
                    command.args(["-c", script, "sh"]).arg(work).arg(out);
                    Ok(command)
                },
            )
        };
        assert!(run("q=1", None, "echo raw > \"$1/raw.xyz\"; echo whole > \"$2/a.tif\"; exit 1").is_err());
        let resumed = run("q=1", None, "test -f \"$1/raw.xyz\" && test -f \"$2/a.tif\" && echo whole > \"$2/b.tif\"");
        let names: Vec<_> = resumed.unwrap().files.into_iter().map(|file| file.name).collect();
        assert_eq!(names, ["#q=1/a.tif", "#q=1/b.tif"], "the next run resumes what the failed one kept");

        let started = Snapshot { source: model.id.clone(), version: "2026-01-01".into(), files: Vec::new() };
        store.put_snapshot(&started).unwrap();
        assert_eq!(run("q=2", Some("2026-01-01"), "echo tile > \"$2/c.tif\"").unwrap().files.len(), 1);
        let err = run("q=2", Some("2019-01-01"), "echo tile > \"$2/c.tif\"").unwrap_err();
        assert!(err.contains("today's data"), "{err}");
    }

    #[test]
    fn a_capture_names_its_parameters_and_its_missing_credential() {
        let scratch = Scratch::new("credential");
        let store = Store::at(&scratch.0);
        let mut source = located(FetchKind::Capture, "https://example.org/source");
        source.id = "corine-land-cover".into();
        source.credential =
            Some(crate::sources::Credential { file: Some("~/.obc-test-no-such-key".into()), ..Default::default() });
        let params = |pairs: &[(&str, &str)]| pairs.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
        let request = |params| Request { refresh: false, source: &source, version: None, params };
        let err =
            fetch(&tooling_root(), &store, &quick(), &request(params(&[("bbox", "7.6,47.9,8.0,48.1")]))).unwrap_err();
        assert!(err.contains("takes no NAME=VALUE"), "{err}");
        let err = fetch(&tooling_root(), &store, &quick(), &request(params(&[]))).unwrap_err();
        assert!(err.contains("blocked: credential missing: ~/.obc-test-no-such-key"), "{err}");
    }

    /// An archive under `root` with `files` at their paths, listed in one manifest with `extra` keys,
    /// each file with the `modified` day `day` unless it is empty.
    fn archive(root: &Path, files: &[(&str, &[u8])], extra: &str, day: &str) {
        let listed: Vec<String> = files
            .iter()
            .map(|(path, bytes)| {
                std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
                std::fs::write(root.join(path), bytes).unwrap();
                let modified = if day.is_empty() { String::new() } else { format!(r#", "modified": "{day}""#) };
                format!(
                    r#"{{"path": "{path}", "bytes": {}, "sha256": "{}"{modified}}}"#,
                    bytes.len(),
                    sha256_hex(bytes)
                )
            })
            .collect();
        std::fs::create_dir_all(root.join("manifest")).unwrap();
        let manifest = format!(r#"{{{extra}"files": [{}]}}"#, listed.join(", "));
        std::fs::write(root.join("manifest/dataset.json"), manifest).unwrap();
    }

    #[test]
    fn the_archive_serves_a_kept_source_before_upstream() {
        let scratch = Scratch::new("archive-serves");
        let store = Store::at(scratch.0.join("store"));
        let (actual, log) = serve(|_, _| not_found());
        let url = actual.replacen("http://", "https://", 1);
        let path = format!("mirror/{}", url.strip_prefix("https://").unwrap());
        let root = scratch.0.join("archive");
        archive(&root, &[(&path, b"land")], r#""version": "2026-10-28", "#, "2026-10-05");
        std::fs::write(root.join("manifest/broken.json"), "{").unwrap();
        let mut land = source(&url, "date");
        let http = || Http::loopback(&actual).with_archive(&root);
        fn request(source: &Source) -> Request<'_> {
            Request { refresh: false, source, version: None, params: vec![] }
        }

        let err = fetch(&tooling_root(), &store, &http(), &request(&land)).unwrap_err();
        assert!(err.ends_with("HTTP 404"), "only a source with `keep = \"archive\"` reads the archive: {err}");
        land.keep = crate::sources::Keep::Archive;
        let refresh = Request { refresh: true, ..request(&land) };
        let err = fetch(&tooling_root(), &store, &http(), &refresh).unwrap_err();
        assert!(err.ends_with("HTTP 404"), "a refresh asks upstream: {err}");
        // A part that an older build linked to the archive file.
        let part = store.partial(&format!("{}.archive", http::key(&url)));
        std::fs::create_dir_all(part.parent().unwrap()).unwrap();
        std::fs::hard_link(root.join(&path), &part).unwrap();
        let before = log.lock().unwrap().len();
        let snapshot = fetch(&tooling_root(), &store, &http(), &request(&land)).unwrap();
        assert_eq!(std::fs::read(root.join(&path)).unwrap(), b"land", "the link leaves the archive file whole");
        assert_eq!(log.lock().unwrap().len(), before, "upstream is not asked, and a bad manifest only warns");
        assert_eq!(snapshot.version, "2026-10-05", "the day of the archived file");
        let file = &snapshot.files[0];
        assert_eq!((file.url.as_str(), file.archive.as_deref()), (url.as_str(), Some(path.as_str())));
        let object = std::fs::metadata(store.object(&file.sha256)).unwrap();
        let archived = std::fs::metadata(root.join(&path)).unwrap();
        assert_eq!(object.ino(), archived.ino(), "a hard link, no second copy");
        assert!(archived.permissions().readonly(), "the read-only object keeps the archive file whole");

        // An archive file is replaced by a rename, and the store keeps the bytes that it linked.
        crate::store::write_atomic(&root.join(&path), b"lane").unwrap();
        let err = fetch(&tooling_root(), &Store::at(scratch.0.join("other")), &http(), &request(&land)).unwrap_err();
        assert!(archive::mismatch(&err), "{err}");
        let stored = Request { version: Some("2026-10-05".into()), ..request(&land) };
        fetch(&tooling_root(), &store, &http(), &stored).expect("the store serves before the archive");
        crate::store::write_atomic(&root.join(&path), b"longer").unwrap();
        let err = fetch(&tooling_root(), &Store::at(scratch.0.join("third")), &http(), &request(&land)).unwrap_err();
        assert!(err.ends_with("HTTP 404"), "a file of another size only warns: {err}");
    }

    #[test]
    fn an_archive_file_of_another_version_is_not_served() {
        let scratch = Scratch::new("archive-version");
        let (actual, _) = serve(|_, _| whole(b"upstream"));
        let url = actual.replacen("http://", "https://", 1);
        let path = format!("mirror/{}", url.strip_prefix("https://").unwrap());
        let root = scratch.0.join("archive");
        archive(&root, &[(&path, b"land")], r#""version": "2026-10-20", "#, "");
        let http = Http::loopback(&actual).with_archive(&root);
        for (version, scheme) in [("2026-10-10".to_string(), "date"), (sha256_hex(b"upstream"), "digest")] {
            let mut land = source(&url, scheme);
            land.keep = crate::sources::Keep::Archive;
            let request = Request { refresh: false, source: &land, version: Some(version), params: vec![] };
            let store = Store::at(scratch.0.join(scheme));
            let file = fetch(&tooling_root(), &store, &http, &request).unwrap().files.remove(0);
            assert_eq!(file.archive, None, "{scheme}: newer than the version, or other bytes");
            assert_eq!(std::fs::read(store.object(&file.sha256)).unwrap(), b"upstream");
        }
    }

    /// A server that does not answer `HEAD` gives a bare head. Of a `keep = "archive"` source, such a
    /// file comes only from the archive, with the day of its manifest: also not with `--refresh`.
    #[test]
    fn a_file_without_a_day_upstream_comes_only_from_the_archive() {
        let scratch = Scratch::new("archive-bare");
        let (actual, _) = serve(|_, _| Reply { status: 405, ..not_found() });
        assert!(quick().head(&actual).unwrap().bare(), "a 405 tells nothing");
        let url = actual.replacen("http://", "https://", 1);
        let mut land = source(&url, "date");
        land.keep = crate::sources::Keep::Archive;
        let request = Request { refresh: false, source: &land, version: None, params: vec![] };
        let (store, root) = (Store::at(scratch.0.join("store")), scratch.0.join("archive"));
        let http = || Http::loopback(&actual).with_archive(&root);
        let err = fetch(&tooling_root(), &store, &http(), &request).unwrap_err();
        assert!(err.contains("only the archive gives it"), "{err}");
        let path = archive::mirror_path(&url).unwrap();
        archive(&root, &[(&path, b"land")], r#""version": "2026-11-02", "#, "2026-11-02");
        let snapshot = fetch(&tooling_root(), &store, &http(), &request).unwrap();
        assert_eq!(
            (snapshot.version.as_str(), snapshot.files[0].archive.as_deref()),
            ("2026-11-02", Some(path.as_str()))
        );
        let err = fetch(&tooling_root(), &store, &http(), &Request { refresh: true, ..request }).unwrap_err();
        assert!(err.contains("only the archive gives it"), "{err}");
        let lu = Source { id: "lu-vtt".into(), ..land.clone() };
        let request = Request { refresh: true, source: &lu, version: None, params: vec![] };
        let err = fetch(&tooling_root(), &store, &http(), &request).unwrap_err();
        assert!(err.contains("run `obc data archive get lu-sentiers`"), "{err}");
    }

    #[test]
    fn a_corine_capture_takes_the_archived_zip_without_the_key() {
        let scratch = Scratch::new("archive-corine");
        let root = scratch.0.join("archive");
        let zip = scratch.0.join("clc.zip");
        let python = crate::engine::python_executable(&tooling_root()).unwrap();
        let made = std::process::Command::new(python)
            .args(["-I", "-c", "import sys, zipfile; zipfile.ZipFile(sys.argv[1], 'w').writestr('clc/DATA/U2018_CLC2018_V2020_20u1.tif', b'raster')"])
            .arg(&zip)
            .status()
            .unwrap();
        assert!(made.success());
        let path = "mirror/land.copernicus.eu/api/en/products/corine-land-cover/clc2018/clc.zip";
        let ids = r#""version": "2026-10-28", "clms_dataset_uid": "0407d497d3c44bcd93ce8fd5bf78596a", "clms_file_id": "3d9e2413-46ca-4f6e-abf8-b6eb429a4e48", "#;
        archive(&root, &[(path, &std::fs::read(&zip).unwrap())], ids, "");
        let mut corine = crate::sources::embedded("corine-land-cover").clone();
        corine.credential =
            Some(crate::sources::Credential { file: Some("~/.obc-test-no-such-key".into()), ..Default::default() });
        let request = Request { refresh: false, source: &corine, version: None, params: vec![] };
        let store = Store::at(scratch.0.join("store"));
        // A capture of a box, from before the source lost its params.
        let boxed = vec![("bbox".to_string(), "8.6,46.85,8.67,46.9".to_string())];
        let tile = sha256_hex(b"tile");
        let old = FileRecord {
            name: "#bbox/a.png".into(),
            url: "https://example.org/#bbox/a.png".into(),
            size: 4,
            sha256: tile,
            retrieved: String::new(),
            archive: None,
        };
        store
            .put_snapshot(&Snapshot { source: corine.id.clone(), version: "2026-10-25".into(), files: vec![old] })
            .unwrap();
        store
            .put_requested(
                &corine.id,
                &Requested { version: "2026-10-25".into(), params: boxed.clone(), files: vec!["#bbox/a.png".into()] },
            )
            .unwrap();
        let mut inputs = crate::product::Inputs::default();
        inputs.serving.insert((corine.id.clone(), boxed), "2026-10-25".into());
        let version = crate::product::version(&inputs, &store, &corine.id, &[]).unwrap();
        assert_eq!(version.map_err(|wanted| wanted.version), Err(None), "a box never serves a request without params");

        let err = fetch(&tooling_root(), &store, &quick(), &request).unwrap_err();
        assert!(err.contains("credential missing"), "{err}");
        let snapshot = fetch(&tooling_root(), &store, &quick().with_archive(&root), &request).unwrap();
        let file = &snapshot.files[0];
        assert!(file.url.ends_with("/U2018_CLC2018_V2020_20u1.tif"), "{}", file.url);
        assert_eq!(file.archive.as_deref(), Some(path));
        assert_eq!(std::fs::read(store.object(&file.sha256)).unwrap(), b"raster");

        let mut bytes = std::fs::read(root.join(path)).unwrap();
        bytes[0] ^= 1;
        std::fs::write(root.join(path), bytes).unwrap();
        let other = Store::at(scratch.0.join("other"));
        let err = fetch(&tooling_root(), &other, &quick().with_archive(&root), &request).unwrap_err();
        assert!(archive::mismatch(&err), "{err}");
    }

    fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                files.extend(walk(&path));
            } else {
                files.push(path);
            }
        }
        files
    }
}
