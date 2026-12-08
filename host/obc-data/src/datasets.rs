//! The datasets of the archive: their definitions in `data/archive/<dataset>.toml`, and how
//! `obc data archive` lists, gets and verifies them in a root of `OBC_DATA_ARCHIVE`. The fetchers
//! read the archive through [`crate::fetch::archive`].

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::date;
use crate::fetch::archive::{self, Listed, Manifest, Missing};
use crate::fetch::http::{self, Expect, Http, S3Keys};
use crate::sources::{Keep, Registry, VersionScheme};
use crate::store::{self, Store};

/// The CDSE S3 API: its requests are signed with the keys of [`CDSE_KEYS`].
const CDSE: &str = "https://eodata.dataspace.copernicus.eu";
const CDSE_KEYS: &str = "~/.config/openbikecomputer/cdse-s3.env";
/// The variable of the Earthdata Login user token of a `cmr` listing.
const EARTHDATA: &str = "EARTHDATA_TOKEN";
const CMR: &str = "https://cmr.earthdata.nasa.gov/search/granules.json";
/// The granules of a page of a CMR search, its largest.
const CMR_PAGE: usize = 2000;
/// How long before its expiry a SAS token is renewed: a download that starts with it has that time.
const SAS_MARGIN: Duration = Duration::from_secs(15 * 60);
/// Downloads at once. Chosen, not measured: the tools before this one ran 4 to 6.
const WORKERS: usize = 4;
/// How often a get writes the manifest while it runs.
const SAVE: Duration = Duration::from_secs(60);

/// `data/archive/<dataset>.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dataset {
    #[serde(skip)]
    pub id: String,
    pub name: String,
    pub sources: Vec<String>,
    pub coverage: String,
    pub version: Option<String>,
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default)]
    pub s3: Vec<S3>,
    #[serde(default)]
    pub stac: Vec<Stac>,
    #[serde(default)]
    pub cmr: Vec<Cmr>,
    #[serde(default)]
    pub kept: bool,
    pub clms: Option<Clms>,
    /// The bytes of its files from a listing of upstream, while no manifest lists them. A get also
    /// needs them on its root when the listing gives no sizes.
    pub bytes_estimate: Option<u64>,
    pub notes: Option<String>,
    /// The `version` kind of its sources.
    #[serde(skip)]
    scheme: Option<VersionScheme>,
}

/// The objects of a bucket listing.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct S3 {
    /// The `https://` URL of the bucket: the URL of an object is `<bucket>/<key>`.
    pub bucket: String,
    pub prefix: String,
    /// A pattern for the key after `prefix`, in which `*` stands for characters other than `/`.
    #[serde(rename = "match")]
    pub pattern: Option<String>,
}

/// One asset of each item of a STAC search, such as the Planetary Computer, whose files a SAS
/// token of their container signs.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stac {
    /// The `search` endpoint of the API.
    pub search: String,
    /// The endpoint that gives the token of a storage account and container:
    /// `<sas>/<account>/<container>`.
    pub sas: String,
    pub collection: String,
    pub asset: String,
    /// `[west, south, east, north]` of the search.
    pub bbox: [f64; 4],
    /// The first and the last day, `YYYY-MM-DD`.
    pub days: [String; 2],
    /// Parts of a file name: the dataset holds a file whose name has one of them.
    pub names: Vec<String>,
}

/// The granules of a NASA CMR search, downloaded with the Earthdata token of [`EARTHDATA`].
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cmr {
    pub provider: String,
    pub short_names: Vec<String>,
    pub version: String,
    /// The `https://` origin of the files, which the token authorizes.
    pub origin: String,
    pub bbox: [f64; 4],
    pub days: [String; 2],
    pub names: Vec<String>,
}

/// A prepackaged file of the CLMS download API.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clms {
    pub dataset: String,
    pub file: String,
}

/// The datasets of `data/archive/` in the repository `root`, each checked against `registry`.
pub fn load(root: &Path, registry: &Registry) -> Result<Vec<Dataset>, String> {
    let dir = root.join("data/archive");
    let entries = fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    toml_paths(&dir, entries.map(|entry| entry.map(|entry| entry.path())))?
        .iter()
        .map(|path| {
            let id = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
            let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            parse(id, &text, registry).map_err(|e| format!("data/archive/{id}.toml: {e}"))
        })
        .collect()
}

/// The `*.toml` paths of `entries` of `dir`, sorted. An entry that cannot be read fails, so that no
/// dataset leaves the catalog without an error.
fn toml_paths(dir: &Path, entries: impl Iterator<Item = std::io::Result<PathBuf>>) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    for path in entries {
        let path = path.map_err(|e| format!("{}: {e}", dir.display()))?;
        if path.extension().is_some_and(|e| e == "toml") {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

fn parse(id: &str, text: &str, registry: &Registry) -> Result<Dataset, String> {
    let mut dataset: Dataset = toml::from_str(text).map_err(|e| e.to_string())?;
    dataset.id = id.to_string();
    if dataset.sources.is_empty() {
        return Err("give `sources`".into());
    }
    for id in &dataset.sources {
        let source = registry.sources.iter().find(|source| &source.id == id);
        let source = source.ok_or_else(|| format!("`{id}` is not a source of data/sources.toml"))?;
        if source.keep != Keep::Archive {
            return Err(format!("source `{id}` does not have `keep = \"archive\"`"));
        }
        if dataset.scheme.is_some_and(|scheme| scheme != source.version) {
            return Err("its sources have different `version` kinds".into());
        }
        dataset.scheme = Some(source.version);
        if let Some(version) = &dataset.version {
            crate::fetch::check_version(source, version)?;
        }
    }
    let listed =
        !dataset.urls.is_empty() || !dataset.s3.is_empty() || !dataset.stac.is_empty() || !dataset.cmr.is_empty();
    if dataset.kept == listed {
        return Err("give `kept = true`, or else `urls`, `s3`, `stac` or `cmr`".into());
    }
    let named = dataset.kept || matches!(dataset.scheme, Some(VersionScheme::Release | VersionScheme::Commit));
    if named && dataset.version.is_none() {
        return Err("give `version`".into());
    }
    if dataset.scheme == Some(VersionScheme::Digest)
        && (dataset.urls.len() != 1 || !dataset.s3.is_empty() || !dataset.stac.is_empty() || !dataset.cmr.is_empty())
    {
        return Err("a dataset of `digest` sources has one URL and no other listing".into());
    }
    if let Some(url) = dataset.urls.iter().find(|url| archive::mirror_path(url).is_none()) {
        return Err(format!("`{url}` is not an `https://` URL of a plain path"));
    }
    if let Some(s3) = dataset.s3.iter().find(|s3| archive::mirror_path(&s3.bucket).is_none()) {
        return Err(format!("the bucket `{}` is not an `https://` URL of a plain path", s3.bucket));
    }
    Ok(dataset)
}

impl Dataset {
    fn declared_digest(&self) -> Option<&str> {
        self.version.as_deref().filter(|_| self.scheme == Some(VersionScheme::Digest))
    }

    /// A digest version needs its file. A date dataset keeps its previous day while no file gives one.
    fn version_of(&self, files: &[Listed], before: Option<&str>, today: &str) -> Option<String> {
        if self.scheme == Some(VersionScheme::Digest) {
            let [file] = files else { return None };
            let hash = &file.sha256;
            return (hash.len() == 64
                && hash.bytes().all(|b| b.is_ascii_hexdigit())
                && self.declared_digest().is_none_or(|want| want.eq_ignore_ascii_case(hash)))
            .then(|| hash.to_ascii_lowercase());
        }
        self.version
            .clone()
            .or_else(|| files.iter().filter_map(|file| file.modified.clone()).max())
            .or_else(|| Some(before.unwrap_or(today).to_string()))
    }
}

/// The client of a get of `dataset`: with the CDSE S3 keys under `home` when a bucket of the
/// dataset is on CDSE.
pub fn client(dataset: &Dataset, home: &Path) -> Result<Http, String> {
    let mut http = Http::new();
    if !dataset.cmr.is_empty() {
        let token = std::env::var(EARTHDATA).ok().filter(|token| !token.is_empty());
        let fix = format!("set it with `obc data source credential {}`", dataset.sources[0]);
        let token = token.ok_or_else(|| format!("{EARTHDATA} is not set; {fix}"))?;
        for cmr in &dataset.cmr {
            http = http.with_bearer(&cmr.origin, token.clone());
        }
    }
    if !dataset.s3.iter().any(|s3| s3.bucket.starts_with(CDSE)) {
        return Ok(http);
    }
    let values = crate::credentials::file_values(home, CDSE_KEYS);
    let need = |name: &str| {
        values.get(name).filter(|value| !value.is_empty()).cloned().ok_or_else(|| {
            format!("{CDSE_KEYS} has no {name}; set it with `obc data source credential {}`", dataset.sources[0])
        })
    };
    let keys = S3Keys {
        access_key_id: need("CDSE_S3_ACCESS_KEY")?,
        secret_access_key: need("CDSE_S3_SECRET_KEY")?,
        region: "default".into(),
    };
    Ok(http.with_s3(CDSE, keys))
}

/// A file that the listing names.
#[derive(Debug, Default, PartialEq)]
struct Item {
    /// `None` for a file of a kept dataset.
    url: Option<String>,
    /// The path under the root.
    path: String,
    bytes: Option<u64>,
    /// The `ETag` of a bucket listing, which a download sends as `If-Match`.
    etag: Option<String>,
    /// The MD5 that a bucket listing gives as the `ETag` of a file of one part.
    md5: Option<String>,
    modified: Option<String>,
    /// The `Last-Modified` time, in seconds since 1970-01-01: a mirrored file gets it as its time.
    modified_at: Option<u64>,
    /// Why upstream gave nothing about the file.
    error: Option<String>,
    /// The `sas` endpoint of the `stac` listing of the file.
    sas: Option<String>,
    /// Upstream answered `HEAD` without an `ETag` and a day: only the bytes tell a new version.
    bare: bool,
}

/// The files of `dataset`: those under `kept/<dataset>/` of `root` for a kept dataset.
fn list(http: &Http, dataset: &Dataset, root: &Path) -> Result<Vec<Item>, String> {
    let mut items = Vec::new();
    if dataset.kept {
        walk(&root.join("kept").join(&dataset.id), root, &mut items)?;
        items.sort_by(|a, b| a.path.cmp(&b.path));
    }
    for url in &dataset.urls {
        let path = archive::mirror_path(url).ok_or_else(|| format!("`{url}` names no mirror path"))?;
        let item = Item { url: Some(url.clone()), path, ..Item::default() };
        items.push(
            match http.archive_head(url).or_else(|e| {
                if http::not_found(&e) || http::refused(&e) {
                    Err(e)
                } else {
                    http.archive_head(url)
                }
            }) {
                // The size of a bare head can be another than that of the body, as a service gives it.
                Ok(head) if head.bare() => Item { bare: true, ..item },
                Ok(head) => Item { bytes: head.bytes, modified: head.modified, modified_at: head.modified_at, ..item },
                Err(error) => Item { error: Some(error), ..item },
            },
        );
    }
    for s3 in &dataset.s3 {
        items.extend(list_s3(s3, |url| http.listing(url))?);
    }
    // The short CMR listing first: its failure then costs no long STAC listing.
    for cmr in &dataset.cmr {
        items.extend(list_cmr(cmr, |url| http.listing_json(url))?);
    }
    for stac in &dataset.stac {
        items.extend(list_stac(stac, |url, body| http.post_listing(url, body))?);
    }
    let mut seen = std::collections::HashSet::new();
    items.retain(|item| seen.insert(item.path.clone()));
    Ok(items)
}

fn walk(dir: &Path, root: &Path, items: &mut Vec<Item>) -> Result<(), String> {
    // Only a folder that is not there has no files: a folder that cannot be read fails the get.
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
        let (path, kind) = (entry.path(), entry.file_type().map_err(|e| e.to_string())?);
        if kind.is_dir() {
            walk(&path, root, items)?;
        } else if kind.is_file() {
            let relative =
                path.strip_prefix(root).ok().and_then(|path| path.to_str()).filter(|path| archive::confined(path));
            let relative = relative.ok_or_else(|| format!("{}: not a plain UTF-8 path", path.display()))?;
            let bytes = entry.metadata().map_err(|e| e.to_string())?.len();
            items.push(Item { path: relative.into(), bytes: Some(bytes), ..Item::default() });
        }
    }
    Ok(())
}

/// The objects that `s3` lists, from the pages that `page` gets.
fn list_s3(s3: &S3, mut page: impl FnMut(&str) -> Result<String, String>) -> Result<Vec<Item>, String> {
    let (mut items, mut token) = (Vec::new(), None);
    loop {
        let url = listing_url(s3, token.as_deref());
        let (objects, next) = page_items(&page(&url)?, s3).map_err(|e| format!("{url}: {e}"))?;
        items.extend(objects);
        match next {
            Some(next) => token = Some(next),
            None => return Ok(items),
        }
    }
}

/// The asset of each item of the search of `stac` whose file name has one of its `names`, from the
/// pages that `post(url, body)` gives. A page names the next one with a link of `rel = "next"`.
fn list_stac(stac: &Stac, mut post: impl FnMut(&str, &[u8]) -> Result<String, String>) -> Result<Vec<Item>, String> {
    let [first, last] = &stac.days;
    // The search takes RFC 3339 times; a bare date range is refused.
    let datetime = format!("{first}T00:00:00Z/{last}T23:59:59Z");
    // Only the href of the asset: a whole item is about 8 kB.
    let fields = serde_json::json!({"include": ["id", format!("assets.{}.href", stac.asset)]});
    let mut body = serde_json::json!({"collections": [stac.collection], "bbox": stac.bbox, "datetime": datetime, "limit": 1000, "fields": fields});
    let (mut url, mut items) = (stac.search.clone(), Vec::new());
    loop {
        let page: serde_json::Value =
            serde_json::from_str(&post(&url, body.to_string().as_bytes())?).map_err(|e| format!("{url}: {e}"))?;
        let features = page["features"].as_array().ok_or_else(|| format!("{url}: a page without `features`"))?;
        let hrefs = features.iter().filter_map(|feature| feature["assets"][&stac.asset]["href"].as_str());
        let signed = |item: Item| Item { sas: Some(stac.sas.clone()), ..item };
        items.extend(hrefs.filter_map(|href| named(href, &stac.names)).map(signed));
        let mut links = page["links"].as_array().into_iter().flatten();
        let Some(next) = links.find(|link| link["rel"] == "next") else { return Ok(items) };
        url = next["href"].as_str().ok_or_else(|| format!("{url}: a next link without `href`"))?.to_string();
        body = next["body"].clone();
    }
}

/// The data file of each granule of the search of `cmr` whose name has one of its `names`, from
/// the pages that `get(url)` gives.
fn list_cmr(cmr: &Cmr, mut get: impl FnMut(&str) -> Result<String, String>) -> Result<Vec<Item>, String> {
    let [west, south, east, north] = cmr.bbox;
    let [first, last] = &cmr.days;
    let names: String = cmr.short_names.iter().map(|name| format!("&short_name={name}")).collect();
    let query = format!(
        "provider={}&version={}{names}&bounding_box={west},{south},{east},{north}&temporal={first}T00:00:00Z,{last}T23:59:59Z",
        cmr.provider, cmr.version
    );
    let mut items = Vec::new();
    for page in 1.. {
        let url = format!("{CMR}?{query}&page_size={CMR_PAGE}&page_num={page}");
        let feed: serde_json::Value = serde_json::from_str(&get(&url)?).map_err(|e| format!("{url}: {e}"))?;
        let entries = feed["feed"]["entry"].as_array().ok_or_else(|| format!("{url}: a page without `entry`"))?;
        for entry in entries {
            let mut links = entry["links"].as_array().into_iter().flatten();
            let data = links.find(|link| {
                link["rel"].as_str().is_some_and(|rel| rel.ends_with("/data#"))
                    && link["href"].as_str().is_some_and(|href| href.starts_with(&cmr.origin))
            });
            items.extend(data.and_then(|link| named(link["href"].as_str()?, &cmr.names)));
        }
        if entries.len() < CMR_PAGE {
            break;
        }
    }
    Ok(items)
}

/// The item of the file at `href`, without its query, when its name has one of `names`.
fn named(href: &str, names: &[String]) -> Option<Item> {
    let url = href.split(['?', '#']).next().unwrap_or(href);
    let name = url.rsplit('/').next().unwrap_or_default();
    if !names.iter().any(|part| name.contains(part.as_str())) {
        return None;
    }
    Some(Item { url: Some(url.to_string()), path: archive::mirror_path(url)?, ..Item::default() })
}

/// The SAS token of each Azure container of the `stac` listings of a dataset, renewed
/// [`SAS_MARGIN`] before the `msft:expiry` of its answer.
struct Sas<'a> {
    /// The text of a `GET` of a URL.
    get: &'a (dyn Fn(&str) -> Result<String, String> + Sync),
    /// The token of each `<sas>/<account>/<container>`, and until when it serves, in seconds from
    /// 1970-01-01.
    tokens: Mutex<HashMap<String, (String, u64)>>,
}

impl Sas<'_> {
    /// `url` with the token of its container from the `sas` endpoint, when it is an Azure blob of
    /// a `stac` listing; else `url`.
    fn sign(&self, url: &str, sas: Option<&str>) -> Result<String, String> {
        let rest = url.strip_prefix("https://").unwrap_or_default();
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (Some(account), Some(sas)) = (host.strip_suffix(".blob.core.windows.net"), sas) else {
            return Ok(url.to_string());
        };
        let key = format!("{sas}/{account}/{}", path.split('/').next().unwrap_or_default());
        let mut tokens = self.tokens.lock().unwrap();
        if tokens.get(&key).is_none_or(|(_, until)| date::now() >= *until) {
            let answer: serde_json::Value =
                serde_json::from_str(&(self.get)(&key)?).map_err(|e| format!("{key}: {e}"))?;
            let token = answer["token"].as_str().ok_or_else(|| format!("{key}: an answer without `token`"))?;
            let expiry = answer["msft:expiry"]
                .as_str()
                .and_then(date::seconds)
                .ok_or_else(|| format!("{key}: an answer without `msft:expiry`"))?;
            tokens.insert(key.clone(), (token.to_string(), expiry.saturating_sub(SAS_MARGIN.as_secs())));
        }
        Ok(format!("{url}?{}", tokens[&key].0))
    }
}

/// The URL of a page of a `ListObjectsV2`, with its query sorted by name as a signature needs it.
fn listing_url(s3: &S3, token: Option<&str>) -> String {
    let encode = |value: &str| crate::r2::s3::encode(value).replace('/', "%2F");
    let token = token.map(|token| format!("continuation-token={}&", encode(token))).unwrap_or_default();
    // A bucket without a path, in virtual-host style, lists at `/`.
    let slash = if s3.bucket["https://".len()..].contains('/') { "" } else { "/" };
    format!("{}{slash}?{token}list-type=2&prefix={}", s3.bucket, encode(&s3.prefix))
}

/// The objects of a page of a bucket listing that `s3` lists, and the token of the next page.
fn page_items(page: &str, s3: &S3) -> Result<(Vec<Item>, Option<String>), String> {
    let mut items = Vec::new();
    for contents in page.split("<Contents>").skip(1) {
        let key = tag(contents, "Key").ok_or("an object without a `Key`")?;
        let rest = key.strip_prefix(&s3.prefix).ok_or_else(|| format!("the key `{key}` is outside the prefix"))?;
        if key.ends_with('/') || !s3.pattern.as_deref().is_none_or(|pattern| matches(pattern, rest)) {
            continue;
        }
        let url = format!("{}/{}", s3.bucket, crate::r2::s3::encode(&key));
        let Some(path) = archive::mirror_path(&url) else {
            eprintln!("obc data: warning: the key `{key}` names no plain path; it is left out");
            continue;
        };
        let bytes = Some(tag(contents, "Size").and_then(|size| size.parse().ok()).ok_or("an object without a `Size`")?);
        let modified_at = tag(contents, "LastModified").and_then(|time| date::seconds(&time));
        let modified = modified_at.map(|seconds| date::format((seconds / 86_400) as i64));
        let etag = tag(contents, "ETag");
        let md5 = etag.as_deref().and_then(md5_of);
        let item = Item { url: Some(url), path, bytes, etag, md5, modified, modified_at, ..Item::default() };
        items.push(item);
    }
    let next = match tag(page, "IsTruncated").as_deref() {
        Some("true") => Some(tag(page, "NextContinuationToken").ok_or("a truncated page without a next token")?),
        _ => None,
    };
    Ok((items, next))
}

/// The MD5 of a file of one part, which S3 and GCS give as its `ETag` in a bucket listing.
fn md5_of(etag: &str) -> Option<String> {
    let hex = etag.trim_matches('"');
    (hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hex.to_ascii_lowercase())
}

/// The text of the first element `name` of `xml`.
fn tag(xml: &str, name: &str) -> Option<String> {
    let start = xml.find(&format!("<{name}>"))? + name.len() + 2;
    let end = start + xml[start..].find(&format!("</{name}>"))?;
    let text = &xml[start..end];
    Some(
        text.replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

/// Whether `text` matches `pattern`, in which `*` stands for characters other than `/`.
fn matches(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((head, tail)) => text.strip_prefix(head).is_some_and(|rest| {
            let run = rest.find('/').unwrap_or(rest.len());
            (0..=run).filter(|&at| rest.is_char_boundary(at)).any(|at| matches(tail, &rest[at..]))
        }),
    }
}

fn manifest_path(root: &Path, id: &str) -> PathBuf {
    root.join("manifest").join(format!("{id}.json"))
}

/// The first root that has the manifest of the dataset `id`.
pub fn holder<'a>(roots: &'a [PathBuf], id: &str) -> Option<&'a PathBuf> {
    roots.iter().find(|root| manifest_path(root, id).is_file())
}

/// The root of a get: `chosen`; else the root that has the manifest; else, for a kept dataset, the
/// root that has its files; else `None`, for the first root with room. A dataset is in one root,
/// so the get refuses while a root is not there.
fn fixed_root(roots: &[PathBuf], dataset: &Dataset, chosen: Option<&Path>) -> Result<Option<PathBuf>, String> {
    mounted(roots)?;
    // A get that stopped before its first manifest leaves its partial work in its root.
    let partial = |root: &&PathBuf| root.join(".partial").join(&dataset.id).is_dir();
    let holder = holder(roots, &dataset.id).or_else(|| roots.iter().find(partial));
    if let Some(chosen) = chosen {
        let chosen = fs::canonicalize(chosen).map_err(|e| format!("{}: {e}", chosen.display()))?;
        let root = roots.iter().find(|root| fs::canonicalize(root).is_ok_and(|root| root == chosen));
        let root = root.ok_or_else(|| format!("{} is not a root of OBC_DATA_ARCHIVE", chosen.display()))?;
        if let Some(holder) = holder.filter(|holder| *holder != root) {
            return Err(format!("{} holds `{}`: a dataset is in one root", holder.display(), dataset.id));
        }
        if dataset.kept && holder.is_none() && !root.join("kept").join(&dataset.id).is_dir() {
            return Err(format!(
                "{} has no kept/{}/: put the files of the dataset there, or give the root that has them",
                root.display(),
                dataset.id
            ));
        }
        return Ok(Some(root.clone()));
    }
    if let Some(root) = holder {
        return Ok(Some(root.clone()));
    }
    if !dataset.kept {
        return Ok(None);
    }
    let root = roots.iter().find(|root| root.join("kept").join(&dataset.id).is_dir());
    root.cloned()
        .map(Some)
        .ok_or_else(|| format!("no root has kept/{}/: put the files of the dataset there", dataset.id))
}

/// Fail while a root does not exist: it can hold what a command writes.
pub(crate) fn mounted(roots: &[PathBuf]) -> Result<(), String> {
    match roots.iter().find(|root| !root.is_dir()) {
        Some(root) => {
            Err(format!("the archive root {} does not exist: create the directory or mount its drive", root.display()))
        }
        None => Ok(()),
    }
}

/// The first root with the free space for `needed` bytes and [`store::RESERVE`] more.
fn roomy(roots: &[PathBuf], needed: u64) -> Result<PathBuf, String> {
    for root in roots {
        if store::free_bytes(root)?.is_none_or(|(_, free)| free >= needed.saturating_add(store::RESERVE)) {
            return Ok(root.clone());
        }
    }
    Err(format!(
        "no root of OBC_DATA_ARCHIVE has {} free and 4 GiB more; give --root",
        crate::engine::runs::bytes(needed)
    ))
}

/// The lock of the dataset `id` in the store: one get or verify of a dataset at a time.
fn lock(store: &Store, id: &str) -> Result<store::Lock, String> {
    store
        .try_lock(&format!("archive-{id}"))?
        .ok_or_else(|| format!("another `obc data archive` command works on `{id}`"))
}

/// What a get did.
pub struct Got {
    pub root: PathBuf,
    pub manifest: Manifest,
    /// Each file that the get could not take. A file of the manifest before stays in it.
    pub errors: Vec<Missing>,
}

/// Get each listed file of `dataset` that its root does not hold, and write its manifest.
pub fn get(
    http: &Http,
    store: &Store,
    dataset: &Dataset,
    roots: &[PathBuf],
    chosen: Option<&Path>,
) -> Result<Got, String> {
    let fixed = fixed_root(roots, dataset, chosen)?;
    let items = list(http, dataset, fixed.as_deref().unwrap_or(Path::new("")))?;
    let root = match fixed {
        Some(root) => root,
        None => {
            roomy(roots, dataset.bytes_estimate.unwrap_or(0).max(items.iter().filter_map(|item| item.bytes).sum()))?
        }
    };
    let _lock = lock(store, &dataset.id)?;
    let path = manifest_path(&root, &dataset.id);
    let old = if path.is_file() { Manifest::read(&path)? } else { Manifest::default() };
    let partial = root.join(".partial").join(&dataset.id);
    let today = date::format(date::today());
    let previous: HashMap<&str, &Listed> = old.files.iter().map(|file| (file.path.as_str(), file)).collect();
    let items = with_lost_kept_files(dataset, items, &old);
    let recorded = recorded(dataset, &old);
    let results: Mutex<Vec<Option<Result<Listed, String>>>> = Mutex::new(items.iter().map(|_| None).collect());
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let text = |url: &str| http.listing_json(url);
    let sas = Sas { get: &text, tokens: Mutex::default() };
    let save = || {
        let manifest = assemble(dataset, &items, &results.lock().unwrap(), &old, &recorded, &root, &today);
        manifest.write(&path).map(|()| manifest)
    };
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..WORKERS.min(items.len()))
            .map(|_| {
                scope.spawn(|| loop {
                    // A signal stops the get after the files that it takes.
                    if crate::engine::runs::signalled() {
                        break;
                    }
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(index) else { break };
                    let old = previous.get(item.path.as_str()).copied();
                    let expected = dataset.declared_digest().or_else(|| recorded.get(item.path.as_str()).copied());
                    let result = take((http, &sas), &root, &partial, item, old, expected);
                    let result = result.map_err(|error| http::shown_in(&error));
                    if let Err(error) = &result {
                        eprintln!("obc data: archive {}: {}: {error}", dataset.id, item.path);
                    }
                    results.lock().unwrap()[index] = Some(result);
                    done.fetch_add(1, Ordering::Relaxed);
                })
            })
            .collect();
        let mut saved = Instant::now();
        while !workers.iter().all(|worker| worker.is_finished()) {
            std::thread::sleep(Duration::from_millis(200));
            if saved.elapsed() >= SAVE {
                if let Err(error) = save() {
                    eprintln!("obc data: warning: {error}");
                }
                eprintln!(
                    "obc data: archive {}: {} of {} files",
                    dataset.id,
                    done.load(Ordering::Relaxed),
                    items.len()
                );
                saved = Instant::now();
            }
        }
    });
    let manifest = save()?;
    if crate::engine::runs::signalled() {
        return Err(format!("the get of `{}` stopped on a signal; run it again: it resumes", dataset.id));
    }
    let results = results.into_inner().unwrap();
    let errors = items
        .iter()
        .zip(results)
        .filter_map(|(item, result)| match result {
            Some(Err(error)) => Some(Missing { path: item.path.clone(), bytes: item.bytes, sha256: None, error }),
            _ => None,
        })
        .collect();
    Ok(Got { root, manifest, errors })
}

/// Whether upstream gives for `item` what the manifest entry `old` recorded: the same size, and
/// the same `ETag` and `Last-Modified` day where upstream gives them. A bare item gives nothing to
/// compare: only its bytes tell.
fn unchanged(old: &Listed, item: &Item) -> bool {
    !item.bare
        && item.bytes.is_none_or(|bytes| bytes == old.bytes)
        && item.etag.as_ref().is_none_or(|etag| old.etag.as_ref() == Some(etag))
        && item.modified.as_ref().is_none_or(|day| old.modified.as_ref() == Some(day))
}

/// The recorded SHA-256 of each file of a kept dataset, of its `files` and of its `missing`.
fn recorded<'a>(dataset: &Dataset, old: &'a Manifest) -> HashMap<&'a str, &'a str> {
    let files = old.files.iter().map(|file| (file.path.as_str(), file.sha256.as_str()));
    let missing = old.missing.iter().filter_map(|file| Some((file.path.as_str(), file.sha256.as_deref()?)));
    files.chain(missing).filter(|_| dataset.kept).collect()
}

/// `items`, and for a kept dataset each file under `kept/<dataset>/` that the manifest records and
/// the listing does not find: it stays in the manifest as missing.
fn with_lost_kept_files(dataset: &Dataset, mut items: Vec<Item>, old: &Manifest) -> Vec<Item> {
    let folder = format!("kept/{}/", dataset.id);
    let found: std::collections::HashSet<String> = items.iter().map(|item| item.path.clone()).collect();
    let paths = old.files.iter().map(|file| &file.path).chain(old.missing.iter().map(|file| &file.path));
    let lost: Vec<Item> = paths
        .filter(|path| dataset.kept && path.starts_with(&folder) && !found.contains(*path))
        .map(|path| Item { path: path.clone(), error: Some("the kept file is not in place".into()), ..Item::default() })
        .collect();
    items.extend(lost);
    items
}

/// The file of `item` in `root`:
/// - the entry `old` of the manifest, when its file is in place and upstream did not change it;
/// - for a kept file, the bytes of its `expected` SHA-256, or else read in place when the manifest
///   has no entry for it: a get never gives a kept file other bytes than the manifest records;
/// - a file on disk whose size and modification day are the `Content-Length` and the
///   `Last-Modified` day of upstream, read in place once;
/// - else downloaded. The download of a bare item replaces the file in place only when its bytes
///   differ, and is dated by the day of the get: one day names one set of bytes.
fn take(
    (http, sas): (&Http, &Sas),
    root: &Path,
    partial: &Path,
    item: &Item,
    old: Option<&Listed>,
    expected: Option<&str>,
) -> Result<Listed, String> {
    if let Some(error) = &item.error {
        return Err(error.clone());
    }
    let file = root.join(&item.path);
    if let Some(old) = old.filter(|old| {
        expected.is_none_or(|want| want.eq_ignore_ascii_case(&old.sha256))
            && in_place(root, old)
            && unchanged(old, item)
    }) {
        return Ok(old.clone());
    }
    let listed = |sha256, bytes| Listed {
        path: item.path.clone(),
        bytes,
        sha256,
        modified: item.modified.clone(),
        etag: item.etag.clone(),
    };
    let Some(url) = &item.url else {
        let (sha256, bytes) = store::hash_file(&file)?;
        return match expected.filter(|want| !want.eq_ignore_ascii_case(&sha256)) {
            Some(want) => Err(format!(
                "the SHA-256 is {sha256}, but the manifest records {want}; to replace a kept file, remove its entry from the manifest"
            )),
            None => Ok(listed(sha256, bytes)),
        };
    };
    if upstream_size_and_day(&file, item) && wrong_magic(&file, &item.path).is_none() {
        let (sha256, md5, bytes) = store::digests(&file)?;
        if item.md5.as_ref().is_some_and(|want| *want != md5) {
            eprintln!("obc data: {}: the MD5 is {md5}, not the one of upstream; downloading it again", file.display());
        } else if expected.is_none_or(|want| want == sha256) {
            return Ok(listed(sha256, bytes));
        }
    }
    let part = partial.join(http::key(url));
    let expect = Expect {
        sha256: expected,
        modified_by: item.modified.as_deref(),
        etag: item.etag.as_deref(),
        bytes: item.bytes,
        md5: item.md5.as_deref(),
        brotli: false,
    };
    // The token of a signed URL stays out of an error, which the manifest keeps.
    let signed = sas.sign(url, item.sas.as_deref())?;
    let got = http.download_to(&part, &signed, &expect).map_err(|e| e.replace(&signed, url));
    let got = got.and_then(|got| magic(&part, &item.path).map(|()| got));
    let got = got.inspect_err(|_| {
        let _ = fs::remove_file(part.with_extension("lock"));
    })?;
    // The modification time of an archive file is the upstream `Last-Modified`.
    if let Some(seconds) = item.modified_at {
        let time = std::time::UNIX_EPOCH + Duration::from_secs(seconds);
        let opened = fs::File::options().write(true).open(&part);
        opened.and_then(|part| part.set_modified(time)).map_err(|e| format!("{}: {e}", part.display()))?;
    }
    let leave = |result| {
        let _ = fs::remove_file(&part);
        let _ = fs::remove_file(part.with_extension("lock"));
        result
    };
    let mut modified = item.modified.clone();
    if item.bare {
        let today = date::format(date::today());
        if let Some(old) = old.filter(|old| in_place(root, old)) {
            if old.sha256.eq_ignore_ascii_case(&got.sha256) {
                return leave(Ok(old.clone()));
            }
            if old.modified.as_deref().is_some_and(|day| day >= today.as_str()) {
                return leave(Err("upstream changed today; get again tomorrow".into()));
            }
        }
        modified = Some(today);
    }
    let parent = file.parent().ok_or("a mirror path has a directory")?;
    fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    fs::rename(&part, &file).map_err(|e| format!("{}: {e}", file.display()))?;
    let _ = fs::remove_file(part.with_extension("lock"));
    eprintln!("obc data: archive got {}", http::shown(url));
    Ok(Listed { modified, ..listed(got.sha256, got.size) })
}

/// The first bytes of a file of each kind whose kind its name tells. An answer of another kind,
/// such as the HTML login page that a refused token gets, is no file of the dataset.
const MAGIC: [(&str, &str, &[&[u8]]); 2] =
    [(".hdf", "an HDF", &[&[0x0e, 0x03, 0x13, 0x01]]), (".tif", "a TIFF", &[b"II*\0", b"MM\0*", b"II+\0", b"MM\0+"])];

/// Whether `file` starts with the magic of the kind of `path`; a file of another kind passes. A
/// file that fails is deleted.
fn magic(file: &Path, path: &str) -> Result<(), String> {
    let Some(kind) = wrong_magic(file, path) else { return Ok(()) };
    let _ = fs::remove_file(file);
    Err(format!("{path}: the answer is not {kind} file"))
}

/// The kind of `path`, such as `an HDF`, when `file` does not start with its magic.
fn wrong_magic(file: &Path, path: &str) -> Option<&'static str> {
    let (_, kind, magics) = MAGIC.iter().find(|(end, ..)| path.ends_with(end))?;
    let mut head = [0; 4];
    let read = fs::File::open(file).and_then(|mut opened| std::io::Read::read_exact(&mut opened, &mut head));
    (read.is_err() || !magics.iter().any(|magic| head == **magic)).then_some(*kind)
}

/// Whether `file` has the size and the modification day that upstream gives for `item`, and
/// upstream gives at least one of them.
fn upstream_size_and_day(file: &Path, item: &Item) -> bool {
    let Some(metadata) = fs::metadata(file).ok().filter(|metadata| metadata.is_file()) else { return false };
    let seconds = metadata.modified().ok().and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
    let day = seconds.map(|seconds| date::format((seconds.as_secs() / 86_400) as i64));
    (item.bytes.is_some() || item.modified.is_some())
        && item.bytes.is_none_or(|bytes| bytes == metadata.len())
        && item.modified.as_ref().is_none_or(|modified| day.as_ref() == Some(modified))
}

/// Whether the file of `listed` is in `root` with its listed size.
fn in_place(root: &Path, listed: &Listed) -> bool {
    fs::metadata(root.join(&listed.path)).is_ok_and(|metadata| metadata.is_file() && metadata.len() == listed.bytes)
}

/// The manifest of the files got so far. A file that is not done yet, or that the get could not
/// take, keeps its entry of the manifest before while that file is in place.
fn assemble(
    dataset: &Dataset,
    items: &[Item],
    results: &[Option<Result<Listed, String>>],
    old: &Manifest,
    recorded: &HashMap<&str, &str>,
    root: &Path,
    today: &str,
) -> Manifest {
    let previous: HashMap<&str, &Listed> = old.files.iter().map(|file| (file.path.as_str(), file)).collect();
    let (mut files, mut missing) = (Vec::new(), Vec::new());
    for (item, result) in items.iter().zip(results) {
        match (result, previous.get(item.path.as_str()).filter(|listed| in_place(root, listed))) {
            (Some(Ok(listed)), _) => files.push(listed.clone()),
            (_, Some(listed)) => files.push((*listed).clone()),
            // A file that a stopped get did not try is not missing yet.
            (None, None) => {}
            (Some(Err(error)), None) => missing.push(Missing {
                path: item.path.clone(),
                bytes: item.bytes,
                sha256: recorded.get(item.path.as_str()).map(|sha256| sha256.to_string()),
                error: error.clone(),
            }),
        }
    }
    Manifest {
        dataset: dataset.id.clone(),
        sources: dataset.sources.clone(),
        name: dataset.name.clone(),
        coverage: dataset.coverage.clone(),
        notes: dataset.notes.clone(),
        version: dataset.version_of(&files, old.version.as_deref(), today),
        got: Some(today.to_string()),
        files,
        missing,
        listed: Some(items.len()),
        clms_dataset_uid: dataset.clms.as_ref().map(|clms| clms.dataset.clone()),
        clms_file_id: dataset.clms.as_ref().map(|clms| clms.file.clone()),
    }
}

/// Read each file of the manifest of the dataset `id` and compare its size and SHA-256. A file
/// that differs moves to `missing`; a mirrored one also moves to `.partial/<id>/rejected/`, so the
/// next get downloads it again. A kept file stays in place, as it has no other source. Gives the
/// files that differ.
pub fn verify(store: &Store, roots: &[PathBuf], dataset: &Dataset) -> Result<Vec<Missing>, String> {
    let id = dataset.id.as_str();
    let root = holder(roots, id).ok_or_else(|| format!("no root of OBC_DATA_ARCHIVE has manifest/{id}.json"))?;
    let _lock = lock(store, id)?;
    let path = manifest_path(root, id);
    let mut manifest = Manifest::read(&path)?;
    let (mut bad, mut reported, count) = (Vec::new(), Instant::now(), manifest.files.len());
    let mut checked = 0;
    manifest.files.retain(|listed| {
        checked += 1;
        if reported.elapsed() >= Duration::from_secs(30) {
            eprintln!("obc data: archive {id}: verified {checked} of {count} files");
            reported = Instant::now();
        }
        let Some(error) = differs(root, listed) else { return true };
        eprintln!("obc data: archive {id}: {}: {error}", listed.path);
        let kept = listed.path.starts_with("kept/");
        let file = root.join(&listed.path);
        if !kept && file.is_file() {
            let aside = root.join(".partial").join(id).join("rejected").join(&listed.path);
            let moved = aside.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::rename(&file, &aside));
            if let Err(e) = moved {
                eprintln!("obc data: warning: {}: {e}", file.display());
            }
        }
        let sha256 = kept.then(|| listed.sha256.clone());
        bad.push(Missing { path: listed.path.clone(), bytes: Some(listed.bytes), sha256, error });
        false
    });
    if !bad.is_empty() {
        if dataset.scheme == Some(VersionScheme::Digest) {
            manifest.version = None;
        }
        manifest.missing.extend(bad.iter().cloned());
        manifest.write(&path)?;
    }
    Ok(bad)
}

/// Why the file of `listed` in `root` is not the one of the manifest.
fn differs(root: &Path, listed: &Listed) -> Option<String> {
    if !in_place(root, listed) {
        return Some(format!("not in place with {} bytes", listed.bytes));
    }
    let file = root.join(&listed.path);
    if let Some(kind) = wrong_magic(&file, &listed.path) {
        return Some(format!("it is not {kind} file"));
    }
    match store::hash_file(&root.join(&listed.path)) {
        Err(error) => Some(error),
        Ok((sha256, _)) if !listed.sha256.eq_ignore_ascii_case(&sha256) => {
            Some(format!("the SHA-256 is {sha256}, but the manifest lists {}", listed.sha256))
        }
        Ok(_) => None,
    }
}

/// The output of `obc data archive status`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ArchiveStatus {
    /// The roots of `OBC_DATA_ARCHIVE`, in order.
    pub roots: Vec<ArchiveRoot>,
    /// Each dataset of `data/archive/`.
    pub datasets: Vec<ArchiveDataset>,
    /// The sources with `keep = "archive"` that no dataset has.
    pub unarchived: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ArchiveRoot {
    pub path: String,
    /// `null` when the root does not exist.
    pub free_bytes: Option<u64>,
}

/// A dataset of the archive.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ArchiveDataset {
    pub dataset: String,
    /// Ids of `data/sources.toml`.
    pub sources: Vec<String>,
    pub coverage: String,
    /// The root that has its manifest.
    pub root: Option<String>,
    pub state: DatasetState,
    /// Why the manifest is `unreadable`.
    pub error: Option<String>,
    pub version: Option<String>,
    /// The day of the last `archive get`.
    pub got: Option<String>,
    /// The files that the last get listed.
    pub listed: usize,
    /// Their bytes, as far as the manifest knows them.
    pub listed_bytes: u64,
    /// The files of the manifest that are in the root with their size: they serve.
    pub verified: usize,
    /// The bytes of the verified files.
    pub bytes: u64,
    /// The `bytes_estimate` of the definition.
    pub bytes_estimate: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum DatasetState {
    /// Each listed file is verified.
    Complete,
    /// A listed file is missing.
    Incomplete,
    /// No root has the manifest.
    Absent,
    /// The manifest cannot be read, or has no `version`: no file of it serves.
    Unreadable,
}

/// The status of each dataset of `datasets`.
pub fn status(datasets: &[Dataset], registry: &Registry, roots: &[PathBuf]) -> ArchiveStatus {
    let free =
        |root: &PathBuf| root.is_dir().then(|| store::free_bytes(root).ok().flatten().map(|(_, free)| free)).flatten();
    let named: std::collections::HashSet<&str> =
        datasets.iter().flat_map(|dataset| dataset.sources.iter().map(String::as_str)).collect();
    ArchiveStatus {
        roots: roots
            .iter()
            .map(|root| ArchiveRoot { path: root.display().to_string(), free_bytes: free(root) })
            .collect(),
        datasets: datasets.iter().map(|dataset| row(dataset, roots)).collect(),
        unarchived: registry
            .sources
            .iter()
            .filter(|source| source.keep == Keep::Archive && !named.contains(source.id.as_str()))
            .map(|source| source.id.clone())
            .collect(),
    }
}

/// The status of `dataset`.
pub fn row(dataset: &Dataset, roots: &[PathBuf]) -> ArchiveDataset {
    row_with_files(dataset, roots, |_, _, _| {})
}

/// The status and each listed path, its expected size and whether its file is in place.
pub(crate) fn row_with_files(
    dataset: &Dataset,
    roots: &[PathBuf],
    mut listed: impl FnMut(String, Option<u64>, bool),
) -> ArchiveDataset {
    let root = holder(roots, &dataset.id);
    let mut row = ArchiveDataset {
        dataset: dataset.id.clone(),
        sources: dataset.sources.clone(),
        coverage: dataset.coverage.clone(),
        root: root.map(|root| root.display().to_string()),
        state: DatasetState::Absent,
        error: None,
        version: None,
        got: None,
        listed: 0,
        listed_bytes: 0,
        verified: 0,
        bytes: 0,
        bytes_estimate: dataset.bytes_estimate,
    };
    let Some(root) = root else { return row };
    let manifest = match Manifest::read(&manifest_path(root, &dataset.id)) {
        Ok(Manifest { version: None, .. }) => Err("no `version`".to_string()),
        read => read,
    };
    let manifest = match manifest {
        Ok(manifest) => manifest,
        Err(error) => {
            (row.state, row.error) = (DatasetState::Unreadable, Some(error));
            return row;
        }
    };
    row.listed = manifest.listed.unwrap_or(manifest.files.len() + manifest.missing.len());
    for file in manifest.files {
        let verified = in_place(root, &file);
        if verified {
            row.verified += 1;
            row.bytes += file.bytes;
        }
        row.listed_bytes += file.bytes;
        listed(file.path, Some(file.bytes), verified);
    }
    for file in manifest.missing {
        row.listed_bytes += file.bytes.unwrap_or(0);
        listed(file.path, file.bytes, false);
    }
    (row.version, row.got) = (manifest.version, manifest.got);
    // A get that lists no file names no dataset: a wrong prefix or an empty folder.
    row.state =
        if row.listed > 0 && row.verified == row.listed { DatasetState::Complete } else { DatasetState::Incomplete };
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetch::tests::{not_found, serve, whole};
    use crate::store::tests::Scratch;

    fn repository() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn the_datasets_of_the_repository_hold_and_a_broken_one_is_refused() {
        let registry = Registry::load(&repository()).unwrap();
        let datasets = load(&repository(), &registry).unwrap();
        assert!(datasets.iter().any(|dataset| dataset.id == "copernicus-glo-30"));
        let cases = [
            (r#"sources = ["no-such-source"]"#, "is not a source"),
            (r#"sources = ["geofabrik-poly"]"#, r#"does not have `keep = "archive"`"#),
            (r#"sources = ["hansen-gfc"]"#, "give `version`"),
            (r#"sources = ["egdi-geology"]"#, "one URL"),
        ];
        for (sources, error) in cases {
            let urls = r#"urls = ["https://example.org/a", "https://example.org/b"]"#;
            let text = format!("name = \"x\"\ncoverage = \"World\"\n{urls}\n{sources}\n");
            let refused = parse("x", &text, &registry).map(|_| ()).unwrap_err();
            assert!(refused.contains(error), "{sources}: {refused}");
        }
    }

    #[test]
    fn a_digest_dataset_only_versions_its_one_file_with_its_verified_hash() {
        let scratch = Scratch::new("datasets-digest");
        let (actual, _) = serve(|index, _| if index == 0 { not_found() } else { whole(b"land") });
        let http = Http::loopback(&actual);
        let url = actual.replacen("http://", "https://", 1);
        let registry = Registry::load(&repository()).unwrap();
        let text = format!("name = \"x\"\nsources = [\"egdi-geology\"]\ncoverage = \"World\"\nurls = [\"{url}\"]\n");
        for listing in [
            r#"stac = [{search="s", sas="s", collection="c", asset="a", bbox=[0,0,1,1], days=["a","b"], names=[]}]"#,
            r#"cmr = [{provider="p", short_names=[], version="1", origin="s", bbox=[0,0,1,1], days=["a","b"], names=[]}]"#,
        ] {
            assert!(parse("x", &format!("{text}{listing}"), &registry).unwrap_err().contains("one URL"));
        }

        let mut dataset = parse("x", &text, &registry).unwrap();
        let roots = [scratch.0.clone()];
        let store = Store::at(scratch.0.join("store"));
        let get = |dataset: &Dataset| get(&http, &store, dataset, &roots, None).unwrap();
        assert_eq!(get(&dataset).manifest.version, None);

        dataset.version = Some(store::sha256_hex(b"other"));
        let mismatch = get(&dataset);
        assert!(mismatch.errors[0].error.contains("SHA-256"), "{:?}", mismatch.errors);
        assert_eq!(mismatch.manifest.version, None);
        assert!(mismatch.manifest.files.is_empty());

        let digest = store::sha256_hex(b"land");
        dataset.version = Some(digest.clone());
        let mut valid = get(&dataset).manifest;
        assert_eq!(valid.version.as_deref(), Some(digest.as_str()));
        let path = manifest_path(&roots[0], "x");
        valid.files[0].sha256.make_ascii_uppercase();
        valid.write(&path).unwrap();
        assert_eq!(get(&dataset).manifest.version.as_deref(), Some(digest.as_str()));
        dataset.version = None;
        assert_eq!(get(&dataset).manifest.version.as_deref(), Some(digest.as_str()));
        fs::remove_file(roots[0].join(&valid.files[0].path)).unwrap();
        assert_eq!(verify(&store, &roots, &dataset).unwrap().len(), 1);
        assert_eq!(Manifest::read(&path).unwrap().version, None);
        assert_eq!(get(&dataset).manifest.version, Some(digest));
    }

    #[test]
    fn an_entry_of_the_catalog_that_cannot_be_read_fails_the_load() {
        let dir = Path::new("data/archive");
        let entries = [Ok(dir.join("b.toml")), Ok(dir.join("notes.txt")), Ok(dir.join("a.toml"))];
        let paths = toml_paths(dir, entries.into_iter()).unwrap();
        assert_eq!(paths, [dir.join("a.toml"), dir.join("b.toml")]);
        let broken = [Ok(dir.join("a.toml")), Err(std::io::Error::other("bad entry"))];
        let err = toml_paths(dir, broken.into_iter()).unwrap_err();
        assert!(err.contains("bad entry"), "{err}");
    }

    #[test]
    fn a_stac_search_follows_its_next_links_and_keeps_the_named_assets_without_their_query() {
        let stac = Stac {
            search: "https://stac.example/search".into(),
            sas: "https://stac.example/sas".into(),
            collection: "modis-10A1-061".into(),
            asset: "NDSI_Snow_Cover".into(),
            bbox: [-10.0, 35.0, 30.0, 70.0],
            days: ["2016-09-01".into(), "2016-09-02".into()],
            names: vec![".h18v04.".into()],
        };
        let blob = |tile: &str| {
            format!("https://acct.blob.core.windows.net/modis/MOD10A1.A2016245.{tile}.061.1_NDSI_Snow_Cover.tif")
        };
        let feature = |tile: &str| serde_json::json!({"assets": {"NDSI_Snow_Cover": {"href": blob(tile)}}});
        let pages = [
            serde_json::json!({"features": [feature("h18v04"), feature("h21v04")],
                               "links": [{"rel": "next", "href": "https://stac.example/search", "body": {"token": "n"}}]}),
            serde_json::json!({"features": [feature("h18v04")], "links": []}),
        ];
        let mut asked = Vec::new();
        let items = list_stac(&stac, |url, body| {
            asked.push((url.to_string(), serde_json::from_slice::<serde_json::Value>(body).unwrap()));
            Ok(pages[asked.len() - 1].to_string())
        })
        .unwrap();
        assert_eq!(asked[0].1["datetime"], "2016-09-01T00:00:00Z/2016-09-02T23:59:59Z");
        assert_eq!(asked[0].1["fields"]["include"], serde_json::json!(["id", "assets.NDSI_Snow_Cover.href"]));
        assert_eq!(asked[1].1, serde_json::json!({"token": "n"}), "the next page posts the body of its link");
        assert_eq!(items.len(), 2, "h21v04 is not named");
        assert_eq!(items[0].url.as_deref(), Some(blob("h18v04").as_str()));
        assert_eq!(items[0].sas.as_deref(), Some("https://stac.example/sas"));
        assert_eq!(
            items[0].path,
            "mirror/acct.blob.core.windows.net/modis/MOD10A1.A2016245.h18v04.061.1_NDSI_Snow_Cover.tif"
        );

        // A blob takes the token of its container, renewed before its expiry; another container
        // has its own token, and another URL stays.
        let gets = AtomicUsize::new(0);
        let expiry = |seconds: u64| {
            date::format((seconds / 86_400) as i64)
                + &format!("T{:02}:{:02}:00Z", seconds / 3600 % 24, seconds / 60 % 60)
        };
        let get = |url: &str| {
            assert!(url.starts_with("https://stac.example/sas/acct/"), "{url}");
            Ok(serde_json::json!({"token": format!("st={}", gets.fetch_add(1, Ordering::Relaxed)), "msft:expiry": expiry(date::now() + 3600)}).to_string())
        };
        let sas = Sas { get: &get, tokens: Mutex::default() };
        let sign = |url: &str| sas.sign(url, Some("https://stac.example/sas")).unwrap();
        let other = "https://acct.blob.core.windows.net/other/a.tif";
        assert_eq!(sign(&blob("h18v04")), format!("{}?st=0", blob("h18v04")));
        assert_eq!(sign(&blob("h18v05")), format!("{}?st=0", blob("h18v05")));
        assert_eq!(sign(other), format!("{other}?st=1"), "a container has its own token");
        sas.tokens.lock().unwrap().get_mut("https://stac.example/sas/acct/modis").unwrap().1 = date::now();
        assert_eq!(sign(&blob("h18v04")), format!("{}?st=2", blob("h18v04")));
        assert_eq!(sas.sign(&blob("h18v04"), None).unwrap(), blob("h18v04"), "a blob of no stac listing stays");
        assert_eq!(sign("https://other.example/a.tif"), "https://other.example/a.tif");
    }

    #[test]
    fn a_log_line_shows_no_query_of_a_signed_url() {
        let line = "GET https://a.blob.core.windows.net/m/x.tif?st=1&sig=k: HTTP 503 — retrying https://b/c?sig=k now";
        let blob = http::shown("https://a.blob.core.windows.net/m/x.tif?st=1&sig=k");
        assert_eq!(
            http::shown_in(line),
            format!("GET {blob}: HTTP 503 — retrying {} now", http::shown("https://b/c?sig=k"))
        );
        assert!(!http::shown_in(line).contains(['?', '=']), "{blob}");
        assert_eq!(http::shown_in("no URL: here https://b/c"), "no URL: here https://b/c");
    }

    #[test]
    fn a_tiff_of_matching_size_and_day_but_wrong_kind_is_fetched_again() {
        let scratch = Scratch::new("datasets-adopt-tiff");
        let (actual, _) = serve(|_, _| whole(b"II*\0"));
        let actual = format!("{actual}.tif");
        let url = actual.replacen("http://", "https://", 1);
        let registry = Registry::load(&repository()).unwrap();
        let text = format!("name = \"x\"\nsources = [\"land-polygons\"]\ncoverage = \"World\"\nurls = [\"{url}\"]\n");
        let dataset = parse("x", &text, &registry).unwrap();
        let store = Store::at(scratch.0.join("store"));
        let file = scratch.0.join(archive::mirror_path(&url).unwrap());
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, b"html").unwrap();
        set_time(&file, date::http_seconds("Mon, 05 Oct 2026 03:43:59 GMT").unwrap());

        let roots = [scratch.0.clone()];
        let got = get(&Http::loopback(&actual), &store, &dataset, &roots, None).unwrap();
        assert!(got.errors.is_empty(), "{:?}", got.errors);
        assert_eq!(fs::read(file).unwrap(), b"II*\0");
        assert_eq!(got.manifest.files[0].sha256, store::sha256_hex(b"II*\0"));
    }

    #[test]
    fn a_file_that_does_not_start_with_the_magic_of_its_kind_does_not_enter_the_mirror() {
        let scratch = crate::store::tests::Scratch::new("archive-magic");
        let file = scratch.0.join("part");
        let write = |bytes: &[u8]| std::fs::write(&file, bytes).unwrap();
        for (path, good) in [("a.hdf", &[0x0e, 0x03, 0x13, 0x01, 0][..]), ("a.tif", b"II*\0\x08"), ("a.tif", b"MM\0+")]
        {
            write(good);
            assert_eq!(magic(&file, path), Ok(()), "{path}");
        }
        write(b"<!DOCTYPE html><html>Earthdata Login</html>");
        let error = magic(&file, "mirror/data.example/MOD10A1.A2025177.h18v04.061.1.hdf").unwrap_err();
        assert!(error.ends_with("the answer is not an HDF file"), "{error}");
        assert!(!file.exists(), "the part goes");
        write(b"<html>");
        assert_eq!(magic(&file, "a.json"), Ok(()), "a kind without a magic passes");
    }

    #[test]
    fn a_cmr_search_takes_the_data_file_of_the_origin_until_a_short_page() {
        let cmr = Cmr {
            provider: "NSIDC_CPRD".into(),
            short_names: vec!["MOD10A1".into(), "MYD10A1".into()],
            version: "61".into(),
            origin: "https://data.example".into(),
            bbox: [-10.0, 35.0, 30.0, 70.0],
            days: ["2025-06-26".into(), "2025-08-31".into()],
            names: vec![".h18v04.".into()],
        };
        let granule = |name: &str| {
            serde_json::json!({"links": [
                {"rel": "ns/fedsearch/1.1/data#", "href": format!("s3://bucket/{name}")},
                {"rel": "ns/fedsearch/1.1/data#", "href": format!("https://data.example/{name}")},
                {"rel": "ns/fedsearch/1.1/browse#", "href": format!("https://data.example/{name}.jpg")},
            ]})
        };
        let mut full: Vec<_> = (0..CMR_PAGE).map(|_| granule("MOD10A1.A2025177.h19v04.061.1.hdf")).collect();
        full[0] = granule("MOD10A1.A2025177.h18v04.061.1.hdf");
        let pages = [full, vec![granule("MYD10A1.A2025177.h18v04.061.1.hdf")]];
        let mut asked = Vec::new();
        let items = list_cmr(&cmr, |url| {
            asked.push(url.to_string());
            Ok(serde_json::json!({"feed": {"entry": pages[asked.len() - 1]}}).to_string())
        })
        .unwrap();
        assert_eq!(asked.len(), 2);
        assert!(asked[1].ends_with("&short_name=MOD10A1&short_name=MYD10A1&bounding_box=-10,35,30,70&temporal=2025-06-26T00:00:00Z,2025-08-31T23:59:59Z&page_size=2000&page_num=2"), "{}", asked[1]);
        let paths: Vec<_> = items.iter().map(|item| item.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "mirror/data.example/MOD10A1.A2025177.h18v04.061.1.hdf",
                "mirror/data.example/MYD10A1.A2025177.h18v04.061.1.hdf"
            ]
        );
    }

    #[test]
    fn a_listing_follows_its_pages_and_gives_the_matching_objects() {
        let s3 = S3 {
            bucket: "https://eodata.dataspace.copernicus.eu/eodata".into(),
            prefix: "t/".into(),
            pattern: Some("*/*_DEM.tif".into()),
        };
        let object = |key: &str, etag: &str| {
            format!("<Contents><Key>{key}</Key><LastModified>2022-05-09T14:26:37.000Z</LastModified><ETag>&quot;{etag}&quot;</ETag><Size>7</Size></Contents>")
        };
        let md5 = "0123456789abcdef0123456789abcdef";
        let first = format!(
            "<ListBucketResult><IsTruncated>true</IsTruncated><NextContinuationToken>n/x=</NextContinuationToken>{}{}{}</ListBucketResult>",
            object("t/A_DEM/A_DEM.tif", md5),
            object("t/A_DEM/AUXFILES/A_EDM_DEM.tif", md5),
            object("t/A_DEM/", md5),
        );
        let second = format!(
            "<ListBucketResult><IsTruncated>false</IsTruncated>{}</ListBucketResult>",
            object("t/B_DEM/B_DEM.tif", "ab-2")
        );
        let mut asked = Vec::new();
        let items = list_s3(&s3, |url| {
            asked.push(url.to_string());
            Ok(if asked.len() == 1 { first.clone() } else { second.clone() })
        })
        .unwrap();
        // The path style of CDSE lists at the bucket path, without a `/` before the query.
        let base = "https://eodata.dataspace.copernicus.eu/eodata?";
        assert_eq!(
            asked,
            [
                format!("{base}list-type=2&prefix=t%2F"),
                format!("{base}continuation-token=n%2Fx%3D&list-type=2&prefix=t%2F")
            ]
        );
        let expected = Item {
            url: Some("https://eodata.dataspace.copernicus.eu/eodata/t/A_DEM/A_DEM.tif".into()),
            path: "mirror/eodata.dataspace.copernicus.eu/eodata/t/A_DEM/A_DEM.tif".into(),
            bytes: Some(7),
            etag: Some(format!("\"{md5}\"")),
            md5: Some(md5.into()),
            modified: Some("2022-05-09".into()),
            modified_at: date::seconds("2022-05-09T14:26:37Z"),
            ..Item::default()
        };
        assert_eq!(items[0], expected);
        assert_eq!((items.len(), items[1].md5.as_deref()), (2, None), "a file of more parts has no MD5");
        let virtual_host = S3 { bucket: "https://bucket.example".into(), prefix: String::new(), pattern: None };
        assert_eq!(listing_url(&virtual_host, None), "https://bucket.example/?list-type=2&prefix=");
    }

    #[test]
    fn an_entry_stays_only_while_upstream_gives_the_same_size_etag_and_day() {
        let old = Listed {
            path: "p".into(),
            bytes: 4,
            sha256: String::new(),
            modified: Some("2026-10-05".into()),
            etag: Some("\"a\"".into()),
        };
        let item =
            Item { bytes: Some(4), etag: Some("\"a\"".into()), modified: Some("2026-10-05".into()), ..Item::default() };
        assert!(unchanged(&old, &item));
        assert!(unchanged(&old, &Item::default()), "upstream gives nothing to compare");
        let newer = Item { modified: Some("2026-10-06".into()), ..Item::default() };
        let larger = Item { bytes: Some(5), ..Item::default() };
        let other = Item { etag: Some("\"b\"".into()), ..Item::default() };
        for changed in [newer, larger, other] {
            assert!(!unchanged(&old, &changed), "{changed:?}");
        }
        let undated = Listed { modified: None, ..old };
        assert!(!unchanged(&undated, &item), "an entry without a day is no proof");
    }

    #[test]
    fn a_get_that_a_signal_stops_or_a_kill_ends_stays_incomplete_without_a_missing_entry_per_file() {
        let scratch = Scratch::new("datasets-stopped");
        let (actual, log) = serve(|_, _| whole(b"land"));
        let url = actual.replacen("http://", "https://", 1);
        let registry = Registry::load(&repository()).unwrap();
        let text = format!("name = \"x\"\nsources = [\"land-polygons\"]\ncoverage = \"World\"\nurls = [\"{url}\"]\n");
        let dataset = parse("x", &text, &registry).unwrap();
        let root = scratch.0.join("archive");
        std::fs::create_dir_all(&root).unwrap();
        let (roots, store) = (vec![root.clone()], Store::at(scratch.0.join("store")));

        // A kill leaves the manifest of the last save: one file of three in place.
        std::fs::create_dir_all(root.join("manifest")).unwrap();
        std::fs::create_dir_all(root.join("mirror")).unwrap();
        std::fs::write(root.join("mirror/a"), b"land").unwrap();
        let file = serde_json::json!({"path": "mirror/a", "bytes": 4, "sha256": "x"});
        let saved = serde_json::json!({"version": "2026-10-01", "files": [file], "missing": [], "listed": 3});
        std::fs::write(root.join("manifest/x.json"), saved.to_string()).unwrap();
        assert_eq!((row(&dataset, &roots).listed, row(&dataset, &roots).state), (3, DatasetState::Incomplete));
        std::fs::remove_file(root.join("manifest/x.json")).unwrap();

        // A signal before the first file: the get lists it, takes none and stops.
        crate::engine::runs::signal();
        let error = get(&Http::loopback(&actual), &store, &dataset, &roots, None).err().unwrap();
        assert!(error.contains("stopped on a signal"), "{error}");
        let manifest = Manifest::read(&root.join("manifest/x.json")).unwrap();
        assert_eq!((manifest.files.len(), manifest.missing.len(), manifest.listed), (0, 0, Some(1)));
        assert_eq!(row(&dataset, &roots).state, DatasetState::Incomplete);
        assert_eq!(log.lock().unwrap().len(), 1, "only the HEAD of the listing");
    }

    #[test]
    fn a_get_downloads_reuses_keeps_an_entry_that_fails_and_reads_a_file_of_upstream_size_and_day() {
        let scratch = Scratch::new("datasets-get");
        // Requests 0 to 2 see the file of 5 October, the later ones that of 6 October; the GET of
        // request 4 fails.
        let (actual, log) = serve(|index, _| match index {
            4 => not_found(),
            _ => {
                let mut reply = whole(b"land");
                if index > 2 {
                    reply.headers.retain(|(name, _)| *name != "Last-Modified");
                    reply.headers.push(("Last-Modified", "Tue, 06 Oct 2026 03:43:59 GMT".into()));
                }
                reply
            }
        });
        let url = actual.replacen("http://", "https://", 1);
        let registry = Registry::load(&repository()).unwrap();
        let text = format!("name = \"x\"\nsources = [\"land-polygons\"]\ncoverage = \"World\"\nurls = [\"{url}\"]\n");
        let dataset = parse("x", &text, &registry).unwrap();
        let root = scratch.0.join("archive");
        std::fs::create_dir_all(&root).unwrap();
        let (roots, store) = (vec![root.clone()], Store::at(scratch.0.join("store")));
        let path = archive::mirror_path(&url).unwrap();
        let http = Http::loopback(&actual);
        let requests = || log.lock().unwrap().len();
        let day = |got: &Got| got.manifest.files[0].modified.clone().unwrap();

        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        assert_eq!(
            (requests(), day(&got), got.manifest.version.as_deref()),
            (2, "2026-10-05".into(), Some("2026-10-05"))
        );
        get(&http, &store, &dataset, &roots, None).unwrap();
        assert_eq!(requests(), 3, "only the HEAD: upstream did not change the file");

        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        assert_eq!((requests(), got.errors.len()), (5, 1), "upstream is newer, and its download fails");
        assert_eq!(day(&got), "2026-10-05", "the intact file of the manifest before stays");

        // Bad bytes with the upstream size and time: only the rejection keeps the get from them.
        std::fs::write(root.join(&path), b"lane").unwrap();
        let upstream = date::http_seconds("Tue, 06 Oct 2026 03:43:59 GMT").unwrap();
        set_time(&root.join(&path), upstream);
        assert_eq!(verify(&store, &roots, &dataset).unwrap().len(), 1);
        assert_eq!(std::fs::read(root.join(".partial/x/rejected").join(&path)).unwrap(), b"lane", "set aside");
        assert_eq!(row(&dataset, &roots).state, DatasetState::Incomplete);
        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        assert_eq!(std::fs::read(root.join(&path)).unwrap(), b"land", "the get downloads the bad file again");
        assert_eq!((requests(), day(&got), got.errors.len()), (7, "2026-10-06".into(), 0));
        assert_eq!(time(&root.join(&path)), upstream, "the exact upstream `Last-Modified`");

        std::fs::remove_file(root.join("manifest/x.json")).unwrap();
        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        assert_eq!(
            (requests(), got.manifest.files.len()),
            (8, 1),
            "the file of upstream size and day is read in place"
        );
        assert!(verify(&store, &roots, &dataset).unwrap().is_empty());
    }

    #[test]
    fn a_failed_head_reports_the_error_and_keeps_the_archived_file() {
        let scratch = Scratch::new("datasets-head-error");
        let (actual, _) = serve(|index, _| if index < 2 { whole(b"land") } else { not_found() });
        let url = actual.replacen("http://", "https://", 1);
        let registry = Registry::load(&repository()).unwrap();
        let text = format!("name = \"x\"\nsources = [\"land-polygons\"]\ncoverage = \"World\"\nurls = [\"{url}\"]\n");
        let dataset = parse("x", &text, &registry).unwrap();
        let store = Store::at(scratch.0.join("store"));
        let roots = [scratch.0.clone()];
        let http = Http::loopback(&actual);
        let first = get(&http, &store, &dataset, &roots, None).unwrap();
        let next = get(&http, &store, &dataset, &roots, None).unwrap();

        let path = archive::mirror_path(&url).unwrap();
        assert_eq!(next.errors.len(), 1);
        assert_eq!(next.errors[0].path, path);
        assert!(next.errors[0].error.ends_with("HTTP 404"), "{:?}", next.errors);
        assert_eq!(next.manifest.files, first.manifest.files);
        assert_eq!(fs::read(scratch.0.join(path)).unwrap(), b"land");
    }

    /// The answer of a service: a URL with a query, and a `HEAD` that the server refuses (405) or
    /// that gives no `ETag`, no day and another size than the body. Only other bytes make a new
    /// version, dated by the day of the get, and one day never names two contents.
    #[test]
    fn a_service_answer_gets_a_new_version_only_when_its_bytes_change() {
        let scratch = Scratch::new("datasets-service");
        // Each get sends a HEAD, then a GET.
        let (actual, log) = serve(|index, _| {
            let bare = |bytes: &[u8]| {
                let mut reply = whole(bytes);
                reply.headers.clear();
                reply
            };
            let status = |code| {
                let mut reply = not_found();
                reply.status = code;
                reply
            };
            match index {
                0 | 2 | 4 | 8 | 12 => status(405),
                1 | 3 | 5 => bare(b"first"),
                6 => bare(&[0; 7079]),
                7 => bare(b"second"),
                9 => bare(b"third"),
                10 | 11 => status(503),
                _ => not_found(),
            }
        });
        let actual = format!("{actual}?SERVICE=WFS&TYPENAMES=a:b");
        let url = actual.replacen("http://", "https://", 1);
        let registry = Registry::load(&repository()).unwrap();
        let text = format!("name = \"x\"\nsources = [\"land-polygons\"]\ncoverage = \"World\"\nurls = [\"{url}\"]\n");
        let dataset = parse("x", &text, &registry).unwrap();
        let root = scratch.0.join("archive");
        std::fs::create_dir_all(&root).unwrap();
        let (roots, store) = (vec![root.clone()], Store::at(scratch.0.join("store")));
        let (http, path) = (Http::loopback(&actual), archive::mirror_path(&url).unwrap());
        let requests = || log.lock().unwrap().len();
        let today = date::format(date::today());
        let mut land = crate::fetch::tests::source(&url, "date");
        land.keep = Keep::Archive;
        let request = crate::fetch::Request { refresh: false, source: &land, version: None, params: vec![] };
        let fetch =
            || crate::fetch::fetch(&repository(), &store, &Http::loopback(&actual).with_archive(&root), &request);

        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        let first = got.manifest.clone();
        assert_eq!(
            (first.files[0].modified.as_deref(), first.version.as_deref()),
            (Some(today.as_str()), Some(today.as_str()))
        );
        assert_eq!(std::fs::read(root.join(&path)).unwrap(), b"first", "at the path of the digest of the query");
        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        assert!(got.errors.is_empty(), "{:?}", got.errors);
        assert_eq!(
            (requests(), &got.manifest.files, &got.manifest.version),
            (4, &first.files, &first.version),
            "same bytes"
        );

        // The first bytes as the version of an earlier day, which the store keeps.
        let mut manifest = got.manifest;
        (manifest.files[0].modified, manifest.version) = (Some("2026-10-01".into()), Some("2026-10-01".into()));
        manifest.write(&root.join("manifest/x.json")).unwrap();
        let old = fetch().unwrap();
        assert_eq!((old.version.as_str(), old.files[0].archive.as_deref()), ("2026-10-01", Some(path.as_str())));
        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        assert!(got.errors.is_empty(), "{:?}", got.errors);
        assert_eq!(
            (requests(), &got.manifest.files, &got.manifest.version),
            (6, &manifest.files, &manifest.version),
            "the same bytes on a later day keep the entry and its version"
        );
        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        assert!(got.errors.is_empty(), "a HEAD size other than the body's checks nothing: {:?}", got.errors);
        assert_eq!(got.manifest.version.as_deref(), Some(today.as_str()), "other bytes on a later day");
        let new = fetch().unwrap();
        assert_eq!(
            (new.version.as_str(), std::fs::read(store.object(&new.files[0].sha256)).unwrap()),
            (today.as_str(), b"second".to_vec())
        );
        let kept = store.snapshot("land", "2026-10-01").unwrap().unwrap();
        assert_eq!(
            std::fs::read(store.object(&kept.files[0].sha256)).unwrap(),
            b"first",
            "the store keeps the old version"
        );

        let before = Manifest::read(&root.join("manifest/x.json")).unwrap();
        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        assert!(got.errors[0].error.contains("upstream changed today"), "{:?}", got.errors);
        assert_eq!(
            (&got.manifest.files, std::fs::read(root.join(&path)).unwrap()),
            (&before.files, b"second".to_vec())
        );
        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        assert_eq!(
            (requests(), got.errors.len(), &got.manifest.files),
            (12, 1, &before.files),
            "a failed HEAD keeps the entry"
        );

        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        let error = &got.errors[0].error;
        assert!(error.ends_with("HTTP 404") && error.contains(&http::shown(&url)) && !error.contains('?'), "{error}");
    }

    fn time(file: &Path) -> u64 {
        let modified = std::fs::metadata(file).unwrap().modified().unwrap();
        modified.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
    }

    fn set_time(file: &Path, seconds: u64) {
        let time = std::time::UNIX_EPOCH + Duration::from_secs(seconds);
        std::fs::File::options().write(true).open(file).unwrap().set_modified(time).unwrap();
    }

    #[test]
    fn a_kept_dataset_lists_the_files_under_its_folder_and_a_dataset_stays_in_its_root() {
        let scratch = Scratch::new("datasets-kept");
        let (first, root) = (scratch.0.join("first"), scratch.0.join("archive"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(root.join("kept/x/a")).unwrap();
        std::fs::write(root.join("kept/x/a/1.tif"), b"one").unwrap();
        let registry = Registry::load(&repository()).unwrap();
        let text = "name = \"x\"\nsources = [\"corine-land-cover\"]\ncoverage = \"Europe\"\nversion = \"2026-10-28\"\nkept = true\n";
        let dataset = parse("x", text, &registry).unwrap();
        let (roots, store) = (vec![first.clone(), root.clone()], Store::at(scratch.0.join("store")));
        let http = Http::with_backoff(Duration::ZERO);
        let err = get(&http, &store, &dataset, &roots, Some(&first)).map(|_| ()).unwrap_err();
        assert!(err.contains("has no kept/x/"), "{err}");
        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        assert_eq!(got.root, root, "the root that has kept/x/");
        let listed = &got.manifest.files[0];
        assert_eq!((listed.path.as_str(), listed.sha256.clone()), ("kept/x/a/1.tif", store::sha256_hex(b"one")));
        assert_eq!(got.manifest.version.as_deref(), Some("2026-10-28"));

        std::fs::write(root.join("kept/x/a/1.tif"), b"oNe").unwrap();
        assert_eq!(verify(&store, &roots, &dataset).unwrap().len(), 1);
        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        assert_eq!(
            (got.errors.len(), got.manifest.files.len()),
            (1, 0),
            "a get never blesses other bytes of a kept file"
        );
        std::fs::write(root.join("kept/x/a/1.tif"), b"one").unwrap();
        let got = get(&http, &store, &dataset, &roots, None).unwrap();
        assert_eq!((got.errors.len(), got.manifest.files.len()), (0, 1), "the recorded bytes take it back");
        let err = get(&http, &store, &dataset, &roots, Some(&first)).map(|_| ()).unwrap_err();
        assert!(err.contains("a dataset is in one root"), "{err}");
        let gone = vec![scratch.0.join("unmounted"), root.clone()];
        let err = get(&http, &store, &dataset, &gone, None).map(|_| ()).unwrap_err();
        assert!(err.contains("mount its drive"), "{err}");
        let status = status(std::slice::from_ref(&dataset), &registry, &gone);
        assert_eq!((status.roots[0].free_bytes, status.datasets[0].state), (None, DatasetState::Complete));
    }

    #[test]
    fn a_kept_folder_that_cannot_be_read_fails_the_get_and_an_empty_listing_is_incomplete() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::new("datasets-unreadable");
        let root = scratch.0.join("archive");
        let locked = root.join("kept/x/locked");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::write(locked.join("1.tif"), b"one").unwrap();
        let registry = Registry::load(&repository()).unwrap();
        let text = "name = \"x\"\nsources = [\"corine-land-cover\"]\ncoverage = \"Europe\"\nversion = \"2026-10-28\"\nkept = true\n";
        let dataset = parse("x", text, &registry).unwrap();
        let (roots, store) = (vec![root.clone()], Store::at(scratch.0.join("store")));
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let result = get(&Http::with_backoff(Duration::ZERO), &store, &dataset, &roots, None).map(|_| ());
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(result.unwrap_err().contains("locked"), "a folder that cannot be read is no empty folder");

        std::fs::create_dir_all(root.join("manifest")).unwrap();
        std::fs::write(root.join("manifest/x.json"), r#"{"version": "2026-10-28", "files": []}"#).unwrap();
        assert_eq!(row(&dataset, &roots).state, DatasetState::Incomplete, "a listing without files");
    }
}
