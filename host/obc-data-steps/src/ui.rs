//! `obc data ui`: the page of this machine on http://127.0.0.1:8700/. It serves the page that
//! `npm run build:data` builds into `builder/web/dist/data/`, and one route: `POST /api/cli` runs
//! this binary as `obc data --json ARGS`. So the page can do only what the CLI can.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{header, Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use obc_data::cli::{Code, Error};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const ADDRESS: &str = "127.0.0.1:8700";

struct Page {
    /// `builder/web/dist/data/`.
    dir: PathBuf,
    /// This binary.
    exe: PathBuf,
    /// The repository root, where each command runs.
    root: PathBuf,
}

/// The body of `POST /api/cli`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    args: Vec<String>,
}

/// The answer to every `POST /api/cli`, a refusal too: the exit status and the JSON of the command.
#[derive(Serialize)]
struct Answer {
    exit: i32,
    output: Value,
}

impl Answer {
    fn failed(exit: i32, error: Error) -> Self {
        Self { exit, output: json!({ "error": error }) }
    }
}

/// Build the page, then serve it until the process stops.
pub fn run(root: &Path) -> Result<(), Error> {
    build(&root.join("builder/web"))?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let page = Arc::new(Page { dir: root.join("builder/web/dist/data"), exe, root: root.to_path_buf() });
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind(ADDRESS).await.map_err(|e| {
            Code::Failed
                .error(format!("{ADDRESS}: {e}"))
                .fix("Another `obc data ui` serves this machine: open http://127.0.0.1:8700/, or stop it first.")
        })?;
        let machine = obc_data::machine();
        eprintln!("obc data ui: the page of {machine} is at http://{ADDRESS}/ until you stop this command (Ctrl-C)");
        axum::serve(listener, router(page)).await.map_err(|e| Error::from(e.to_string()))
    })
}

/// `npm run build:data` in `builder/web`, with its output on standard error.
fn build(web: &Path) -> Result<(), Error> {
    if Command::new("npm").arg("--version").stdout(Stdio::null()).status().is_err() {
        return Err(Code::Failed
            .error("npm is not on PATH")
            .fix("Install Node 22 or newer, then run `obc data ui` again."));
    }
    if !web.join("node_modules").is_dir() {
        return Err(Code::Usage
            .error("builder/web has no node_modules")
            .fix("Run `npm ci` in builder/web, then run `obc data ui` again."));
    }
    eprintln!("obc data ui: npm run build:data (in builder/web)");
    let status = Command::new("npm")
        .args(["run", "build:data"])
        .current_dir(web)
        .stdout(std::io::stderr())
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(Code::Failed
            .error("`npm run build:data` failed")
            .fix("Correct what it says above, then run `obc data ui` again."));
    }
    Ok(())
}

fn router(page: Arc<Page>) -> Router {
    Router::new().route("/api/cli", post(cli)).fallback(file).layer(middleware::from_fn(guard)).with_state(page)
}

async fn guard(request: Request, next: Next) -> Response {
    let why = {
        let header = |name| request.headers().get(name).and_then(|value| value.to_str().ok());
        refusal(request.method(), header(header::HOST), header(header::ORIGIN), header(header::CONTENT_TYPE))
    };
    let Some(why) = why else { return next.run(request).await };
    let fix = "Open the page at http://127.0.0.1:8700/ on this machine, or with `obc data open HOST`.";
    (StatusCode::FORBIDDEN, Json(Answer::failed(2, Code::Usage.error(why).fix(fix)))).into_response()
}

/// Why the page refuses a request. It answers only a browser on this machine or at the end of an
/// SSH tunnel to it: the Host is loopback at any port, which stops DNS rebinding; an Origin is the
/// page itself, which stops other sites and other pages on this machine; and a POST is JSON, which
/// a plain form cannot send.
fn refusal(
    method: &Method,
    host: Option<&str>,
    origin: Option<&str>,
    content_type: Option<&str>,
) -> Option<&'static str> {
    if !host.is_some_and(loopback) {
        return Some("the Host of the request is not this machine");
    }
    if origin.is_some_and(|origin| origin.strip_prefix("http://") != host) {
        return Some("the request comes from another page");
    }
    let json =
        content_type.is_some_and(|value| value.split(';').next().unwrap_or_default().trim() == "application/json");
    if method == Method::POST && !json {
        return Some("a POST to the page is application/json");
    }
    None
}

/// Whether `host`, with or without a port, is this machine.
fn loopback(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(rest) => rest.split_once(']'),
        None => Some(host.split_once(':').unwrap_or((host, ""))),
    };
    matches!(name, Some(("127.0.0.1" | "localhost" | "::1", port)) if port.is_empty() || port.trim_start_matches(':').bytes().all(|b| b.is_ascii_digit()))
}

async fn cli(State(page): State<Arc<Page>>, Json(ask): Json<Ask>) -> Response {
    if let Some(error) = refused(&ask.args) {
        return (StatusCode::FORBIDDEN, Json(Answer::failed(2, error))).into_response();
    }
    Json(answer(page.exe.clone(), page.root.clone(), ask.args).await).into_response()
}

/// Why the page does not run `obc data ARGS`: it runs only the commands that its screens use, and
/// each is named here.
fn refused(args: &[String]) -> Option<Error> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let name = |word: &str| !word.starts_with('-');
    let allowed = match words[..] {
        [] | ["setup"] | ["runs"] | ["areas"] => true,
        ["sources", ref rest @ ..] => area(rest).is_some_and(|rest| versions(rest) == Some(&[][..])),
        ["get", ref rest @ ..] => {
            let first = rest.iter().position(|word| word.starts_with('-')).unwrap_or(rest.len());
            let rest = area(&rest[first..]).and_then(versions);
            let review = match rest {
                Some(["--dry-run"]) => true,
                Some(["--expect", id]) => name(id),
                _ => false,
            };
            first > 0 && review
        }
        // Not `serve` in the foreground: it answers only when it ends.
        ["serve", target, "--detach"] => name(target),
        // Not `--follow`: it answers only when the run ends.
        ["runs", run] | ["runs", run, "--stop"] => name(run),
        ["update", target, ref rest @ ..] => name(target) && reviewed(rest),
        // The page asks before it runs a command that changes an R2 target, so it sends `--yes`.
        ["rollback", target, "--expect", id] | ["rollback", target, "--expect", id, "--yes"] => {
            name(target) && name(id)
        }
        // The page shows the review first; the review asks the consent to a format change.
        ["publish", target, "--dry-run"] => name(target),
        ["publish", target, "--expect", id, "--yes"]
        | ["publish", target, "--expect", id, "--accept-format-change", "--yes"] => name(target) && name(id),
        _ => false,
    };
    let command = ["obc", "data"].into_iter().chain(words).collect::<Vec<_>>().join(" ");
    (!allowed).then(|| Code::Usage.error(format!("the page does not run `{command}`")).fix("Run it in a terminal."))
}

/// Whether the words after `update TARGET` are settings flags with their values, then `--dry-run`
/// for a review, `--plan` for the run that plans, or `--expect ID` that starts the update of a review.
fn reviewed(mut rest: &[&str]) -> bool {
    const SETTINGS: [&str; 8] = ["--region", "--box", "--add", "--remove", "--refresh", "--source", "--only", "--keep"];
    loop {
        match rest {
            ["--dry-run"] | ["--plan"] => return true,
            ["--expect", id] => return !id.starts_with('-'),
            // A box can start with a minus: `--box -5,40,-4,41`.
            [flag, value, more @ ..] if SETTINGS.contains(flag) && (*flag == "--box" || !value.starts_with('-')) => {
                rest = more
            }
            _ => return false,
        }
    }
}

/// The words after `--region ID` or `--box W,S,E,N` at the start of `rest`.
fn area<'a, 'b>(rest: &'a [&'b str]) -> Option<&'a [&'b str]> {
    match rest {
        ["--region", region, more @ ..] if !region.starts_with('-') => Some(more),
        // A box can start with a minus: `--box -5,40,-4,41`.
        ["--box", _, more @ ..] => Some(more),
        _ => None,
    }
}

/// The words after the `--source SOURCE@VERSION` flags at the start of `rest`.
fn versions<'a, 'b>(mut rest: &'a [&'b str]) -> Option<&'a [&'b str]> {
    while let ["--source", version, more @ ..] = rest {
        if version.starts_with('-') || !version.contains('@') {
            return None;
        }
        rest = more;
    }
    Some(rest)
}

/// Run `exe --json ARGS` in `root`, with nothing on its standard input; its standard error goes to
/// the log of the page. The command runs in a task of its own, so a request that ends first (a page
/// that stops waiting, a reload, a closed tunnel) neither stops the command nor closes the pipe
/// that it writes to.
async fn answer(exe: PathBuf, root: PathBuf, args: Vec<String>) -> Answer {
    let command = tokio::spawn(async move {
        let child = tokio::process::Command::new(&exe)
            .arg("--json")
            .args(&args)
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn();
        let output = match child {
            Ok(child) => child.wait_with_output().await,
            Err(e) => Err(e),
        };
        (output.map_err(|e| format!("{}: {e}", exe.display())), args)
    });
    let (output, args) = match command.await {
        Ok(done) => done,
        Err(e) => return Answer::failed(1, Code::Failed.error(format!("the command stopped: {e}"))),
    };
    let output = match output {
        Ok(output) => output,
        Err(e) => return Answer::failed(1, Code::Failed.error(e)),
    };
    let exit = output.status.code().unwrap_or(1);
    match serde_json::from_slice(&output.stdout) {
        Ok(output) => Answer { exit, output },
        Err(_) => Answer::failed(
            if exit == 0 { 1 } else { exit },
            Code::Failed
                .error(format!("`obc data {}` wrote no JSON", args.join(" ")))
                .fix("Run the command in a terminal to see what it writes."),
        ),
    }
}

async fn file(State(page): State<Arc<Page>>, method: Method, uri: Uri) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let Some(path) = file_in(&page.dir, uri.path()) else { return StatusCode::NOT_FOUND.into_response() };
    match tokio::fs::read(&path).await {
        Ok(bytes) => ([(header::CONTENT_TYPE, content_type(&path))], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The file of the URL path `path` in `dir`, where `/` is the page. A part that is empty, `.` or
/// `..`, or that holds `\`, names nothing, so no path leaves `dir`.
fn file_in(dir: &Path, path: &str) -> Option<PathBuf> {
    let path = path.strip_prefix('/')?;
    if path.is_empty() {
        return Some(dir.join("data.html"));
    }
    let mut file = dir.to_path_buf();
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains('\\') {
            return None;
        }
        file.push(part);
    }
    Some(file)
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_answers_only_this_machine_and_json_posts() {
        let (get, post) = (Method::GET, Method::POST);
        let json = Some("application/json");
        let cases = [
            (&get, Some("127.0.0.1:8700"), None, None, true),
            (&get, Some("localhost:8701"), None, None, true),
            (&get, Some("[::1]:8700"), None, None, true),
            (&get, Some("localhost"), None, None, true),
            (
                &post,
                Some("localhost:5173"),
                Some("http://localhost:5173"),
                Some("application/json; charset=utf-8"),
                true,
            ),
            (&get, None, None, None, false),
            (&get, Some("rebound.example:8700"), None, None, false),
            (&get, Some("127.0.0.1.rebound.example"), None, None, false),
            (&get, Some("localhost:80@rebound.example"), None, None, false),
            (&post, Some("127.0.0.1:8700"), Some("http://127.0.0.1:8700"), json, true),
            (&post, Some("localhost:8701"), Some("http://localhost:8701"), json, true),
            (&post, Some("127.0.0.1:8700"), Some("https://other.example"), json, false),
            (&post, Some("127.0.0.1:8700"), Some("http://localhost:3000"), json, false),
            (&post, Some("localhost:8700"), Some("http://127.0.0.1:8700"), json, false),
            (&post, Some("127.0.0.1:8700"), Some("null"), json, false),
            (&post, Some("127.0.0.1:8700"), None, Some("text/plain"), false),
            (&post, Some("127.0.0.1:8700"), None, None, false),
        ];
        for (method, host, origin, content_type, answered) in cases {
            let refusal = refusal(method, host, origin, content_type);
            assert_eq!(refusal.is_none(), answered, "{method} {host:?} {origin:?} {content_type:?}: {refusal:?}");
        }
    }

    #[test]
    fn a_url_path_names_only_a_file_in_the_page() {
        let dir = Path::new("/srv/page");
        assert_eq!(file_in(dir, "/"), Some(dir.join("data.html")));
        assert_eq!(file_in(dir, "/assets/data.js"), Some(dir.join("assets/data.js")));
        for path in
            ["/../secret", "/assets/../../secret", "/./data.html", "//etc/passwd", "/assets/..\\..\\secret", "relative"]
        {
            assert_eq!(file_in(dir, path), None, "{path}");
        }
    }

    /// A stand-in for this binary in a folder of its own.
    #[cfg(unix)]
    fn stand_in(script: &str) -> (tempfile::TempDir, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("obc-data");
        std::fs::write(&exe, script).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        (dir, exe)
    }

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[cfg(unix)]
    #[test]
    fn the_page_runs_an_allowed_command_and_answers_its_json_and_exit_status() {
        for args in [
            &["ui"][..],
            &["open", "bake"],
            &["runs", "r1", "--follow"],
            &["runs", "r1", "--stop", "--follow"],
            &["runs", "--stop"],
            &["r2", "list"],
            &["areas", "freiburg"],
            &["source", "refresh", "natural-earth"],
            &["source", "credential", "dtm-dk"],
            &["source", "prepare", "wiki", "--dry-run"],
            &["areas", "--at", "8,48"],
            &["sources"],
            &["sources", "--layer"],
            &["sources", "--region"],
            &["sources", "--region", "--layer"],
            &["sources", "--box"],
            &["sources", "--region", "grimsel", "--check-now"],
            &["sources", "--region", "grimsel", "--source", "--dry-run"],
            &["sources", "--region", "grimsel", "--dry-run"],
            &["get", "--region", "grimsel", "--dry-run"],
            &["get", "terrain", "--dry-run"],
            &["get", "terrain", "--region", "grimsel"],
            &["get", "terrain", "--region", "grimsel", "--yes"],
            &["get", "terrain", "--region", "grimsel", "--expect"],
            &["get", "terrain", "--region", "grimsel", "--expect", "--dry-run"],
            &["get", "terrain", "--region", "grimsel", "--dry-run", "--expect", "7a1c"],
            &["get", "terrain", "--region", "grimsel", "--source", "geofabrik-extracts", "--dry-run"],
            &["get", "terrain", "--languages", "en", "--region", "grimsel", "--dry-run"],
            &["update", "local"],
            &["update", "local", "--yes"],
            &["update", "local", "--dry-run", "--expect", "4c1e"],
            &["update", "local", "--plan", "--expect", "4c1e"],
            &["update", "local", "--expect"],
            &["update", "local", "--accept-format-change", "--expect", "4c1e"],
            &["update", "local", "--region", "--dry-run"],
            &["update", "local", "--only", "--expect", "4c1e"],
            &["update", "--dry-run"],
            &["update", "local", "--detach", "--dry-run"],
            &["rollback", "local", "--expect", "2c91", "--yes", "--yes"],
            &["rollback", "local"],
            &["rollback", "prod", "--yes"],
            &["rollback", "prod", "--yes", "--expect", "2c91"],
            &["rollback", "prod", "--expect", "--yes"],
            &["update", "prod", "--expect", "4c1e", "--yes", "--accept-format-change"],
            &["update", "local", "--expect", "4c1e", "--accept-format-change"],
            &["update", "prod", "--expect", "4c1e", "--yes"],
            &["rollback", "--yes"],
            &["unlock", "prod", "--yes"],
            &["serve", "local"],
            &["serve", "--detach"],
            &["router", "prod"],
            &["clean"],
            &["clean", "--apply", "--yes"],
            &["deploy"],
            &["deploy", "tiles", "--dry-run"],
            &["r2", "legacy", "prod"],
            &["publish", "prod"],
            &["publish", "prod", "--expect", "4c1e"],
            &["publish", "prod", "--yes", "--expect", "4c1e"],
            &["publish", "prod", "--expect", "--yes"],
            &["--help"],
        ] {
            assert!(refused(&words(args)).is_some(), "{args:?}");
        }
        for args in [
            &[][..],
            &["setup"],
            &["runs"],
            &["areas"],
            &["sources", "--region", "europe/germany,europe/austria"],
            &["sources", "--region", "germany", "--source", "geofabrik-extracts@2026-12-01"],
            &["sources", "--box", "-5,40,-4,41"],
            &["serve", "local", "--detach"],
            &["get", "terrain", "--region", "germany", "--dry-run"],
            &["get", "copernicus-glo-30", "terrain", "--box", "-5,40,-4,41", "--dry-run"],
            &["get", "terrain", "--region", "germany", "--source", "geofabrik-extracts@2026-12-01", "--expect", "7a1c"],
            &["runs", "r1"],
            &["runs", "r1", "--stop"],
            &["update", "local", "--dry-run"],
            &["update", "local", "--region", "freiburg", "--add", "snow", "--refresh", "wiki=30", "--dry-run"],
            &["update", "local", "--box", "-5,40,-4,41", "--only", "device/map", "--dry-run"],
            &["update", "prod", "--source", "geofabrik-extracts@2026-12-01", "--keep", "planner/terrain", "--plan"],
            &["update", "local", "--region", "freiburg", "--expect", "4c1e"],
            &["rollback", "local", "--expect", "2c91"],
            &["rollback", "prod", "--expect", "2c91", "--yes"],
            &["publish", "prod", "--dry-run"],
            &["publish", "prod", "--expect", "4c1e", "--yes"],
            &["publish", "prod", "--expect", "4c1e", "--accept-format-change", "--yes"],
        ] {
            assert!(refused(&words(args)).is_none(), "{args:?}");
        }

        let (dir, exe) = stand_in("#!/bin/sh\nprintf '{\"args\":\"%s\",\"in\":\"%s\"}' \"$*\" \"$(pwd)\"\nexit 3\n");
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let answer = runtime.block_on(answer(exe.clone(), dir.path().into(), words(&["setup"])));
        let root = dir.path().canonicalize().unwrap();
        assert_eq!(answer.exit, 3);
        assert_eq!(answer.output, json!({ "args": "--json setup", "in": root.to_str().unwrap() }));

        std::fs::write(&exe, "#!/bin/sh\necho 'not json'\n").unwrap();
        let answer = runtime.block_on(super::answer(exe, dir.path().into(), words(&["setup"])));
        assert_eq!(answer.exit, 1);
        assert_eq!(answer.output["error"]["message"], "`obc data setup` wrote no JSON");
    }

    #[cfg(unix)]
    #[test]
    fn a_command_finishes_and_writes_all_its_output_after_its_request_ends() {
        // More output than a pipe holds: the command stops at its first failed write unless the
        // page still reads its standard output.
        let (dir, exe) = stand_in("#!/bin/sh\nset -e\nsleep 0.3\nhead -c 300000 /dev/zero | tr '\\0' x\ntouch done\n");
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let request = answer(exe, dir.path().into(), words(&["setup"]));
            assert!(tokio::time::timeout(std::time::Duration::from_millis(100), request).await.is_err());
            for _ in 0..100 {
                if dir.path().join("done").exists() {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            panic!("the command did not finish after its request ended");
        });
    }
}
