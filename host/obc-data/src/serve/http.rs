//! What `obc data serve` answers over HTTP: the API of each planner release whose services
//! answer, and for a dir target the pointers of the current release, the files of the target, and
//! its tiles.

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};

use axum::body::Body;
use axum::extract::{ConnectInfo, Path as Params, Request, State};
use axum::handler::Handler;
use axum::http::{header, HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::{Extension, Json, Router};
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;

use super::gate::{self, Gate};
use super::services::SERVICES;
use super::{Served, PLANNER};
use crate::release::POINTERS;

/// What the follower gives the HTTP side.
#[derive(Default)]
pub struct View {
    /// The release that clients get.
    pub current: Option<Served>,
    /// What the services of each planner release of the follower do, by its id.
    pub planners: BTreeMap<String, Planner>,
}

/// What the services of a planner release do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planner {
    pub status: Status,
    /// The port on this machine of each of the [`SERVICES`] that answers.
    pub ports: [Option<u16>; SERVICES.len()],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Its files download, or a service starts.
    Starting,
    /// Each service answers.
    Ready,
    /// Its files are on disk, and its services do not run.
    Installed,
    /// Why its fetch failed, or why each failed service stopped.
    Failed(String),
}

pub type Shared = Arc<RwLock<View>>;

/// What `/planner-api/version` answers: the commit of the program, which
/// `tools/vps/deploy-services.sh` builds with `OBC_DATA_COMMIT`, and the format of each layer that
/// its services read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub commit: Option<String>,
    /// None for the tiles Worker, which answers in the same form.
    #[serde(default)]
    pub formats: BTreeMap<String, u32>,
    /// The [`crate::release::FORMAT`] that it reads; 0 from the tiles Worker and from a follower built
    /// before it said.
    #[serde(default)]
    pub manifest: u32,
    /// The formats of `public/grid.json` that the tiles Worker reads; none from the follower.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grids: Vec<u32>,
}

/// The commit that this program was built from, when its build named one.
pub const COMMIT: Option<&str> = option_env!("OBC_DATA_COMMIT");

/// The [`Gate`]s of each service that answers, by its port, its place in [`SERVICES`] and whether
/// they take its reads. The gates of a service go when it stops.
struct Gates {
    /// The requests that each of the [`SERVICES`] takes at once.
    slots: [usize; SERVICES.len()],
    open: Mutex<HashMap<(u16, usize, bool), Arc<Gate>>>,
}

impl Gates {
    /// The gate that a request of `method` to `path` of the service `service` at `port` passes, and
    /// whether it is a shape request: a routing request other than `POST /v1/route`, also in another
    /// spelling, which gets at most half the workers. A GET or HEAD reads: it has a gate of its own,
    /// so it never waits behind work. The gates of services that `view` names no more go.
    fn of(&self, view: &View, service: usize, port: u16, method: &Method, path: &str) -> (Arc<Gate>, bool) {
        let mut open = self.open.lock().unwrap();
        let live = |port, service: usize| view.planners.values().any(|planner| planner.ports[service] == Some(port));
        open.retain(|(port, service, _), _| live(*port, *service));
        let slots = self.slots[service];
        let read = method == Method::GET || method == Method::HEAD;
        let route = method == Method::POST && path.split('?').next() == Some("/v1/route");
        let shape = !read && SERVICES[service].name == "routing" && !route;
        let gate = open.entry((port, service, read)).or_insert_with(|| Gate::new(slots, (slots / 2).max(1)));
        (gate.clone(), shape)
    }
}

/// Whether each planner release is ready at `/planner-api/releases/<id>/ready`, its API at
/// `/planner-api/releases/<id>/<service>/`, the downloads of the current release at
/// `/planner-offline/`, and `version` at `/planner-api/version`. Each service takes at most
/// `slots` requests at once, its [`SERVICES`] in order, and as many reads, in the turns of
/// [`Gate`]. With
/// `files`, a dir target and the port of its tile server on this machine: also the pointers of
/// the current release and the files of the target, and a path that names no file goes to the
/// tile server. Any origin may read it. Serve it with `ConnectInfo<SocketAddr>`.
pub fn router(shared: Shared, files: Option<(&Path, u16)>, version: Version, slots: [usize; SERVICES.len()]) -> Router {
    let version = Json(version);
    let mut router = Router::new()
        .route("/planner-api/version", get(|| async move { ([(header::CACHE_CONTROL, "no-store")], version) }))
        .route("/planner-api/releases/{id}/ready", get(ready))
        .route("/planner-api/releases/{id}/{service}/{*path}", any(api))
        .route("/planner-offline/{*path}", any(offline));
    if let Some((dir, tiles)) = files {
        let files = ServeDir::new(dir).append_index_html_on_directories(false).fallback(forward_all.with_state(tiles));
        router = router
            .route(&format!("/{}", POINTERS[0]), get(pointer))
            .route(&format!("/{PLANNER}"), get(pointer))
            .fallback_service(files);
    }
    let gates = Arc::new(Gates { slots, open: Mutex::default() });
    router.with_state(shared).layer(Extension(gates)).layer(CorsLayer::permissive())
}

/// The port of the service `name` of the planner release `planner`, while it answers.
fn port(view: &View, planner: &str, name: &str) -> Option<u16> {
    let at = SERVICES.iter().position(|service| service.name == name)?;
    view.planners.get(planner)?.ports[at]
}

/// 200 when the services of the planner release `id` answer; 503 while they start, while they do
/// not run, or after one failed, with the reason; 404 when no release that the target names has it.
async fn ready(State(shared): State<Shared>, Params(id): Params<String>) -> Response {
    let planner = shared.read().unwrap().planners.get(&id).map(|planner| planner.status.clone());
    let (status, body) = match planner {
        Some(Status::Ready) => (StatusCode::OK, json!({"state": "ready"})),
        Some(Status::Starting) => (StatusCode::SERVICE_UNAVAILABLE, json!({"state": "starting"})),
        Some(Status::Installed) => (StatusCode::SERVICE_UNAVAILABLE, json!({"state": "installed"})),
        Some(Status::Failed(reason)) => {
            (StatusCode::SERVICE_UNAVAILABLE, json!({"state": "failed", "reason": format!("not ready: {reason}")}))
        }
        None => {
            let reason = format!("no release of the target has the planner release {id}");
            (StatusCode::NOT_FOUND, json!({"state": "unknown", "reason": reason}))
        }
    };
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

async fn api(
    State(shared): State<Shared>,
    Extension(gates): Extension<Arc<Gates>>,
    Params((id, name, _)): Params<(String, String, String)>,
    request: Request,
) -> Response {
    let service = SERVICES.iter().position(|service| service.name == name);
    let (known, found) = {
        let view = shared.read().unwrap();
        (view.planners.contains_key(&id), service.zip(port(&view, &id, &name)))
    };
    let Some(service) = service.filter(|_| known) else {
        return (StatusCode::NOT_FOUND, format!("No {name} service of planner release {id} runs here."))
            .into_response();
    };
    let Some((_, port)) = found else {
        return busy(&format!("The {name} service restarts. Try again shortly."));
    };
    let prefix = format!("/planner-api/releases/{id}/{name}");
    let rest = request.uri().path_and_query().map_or("", |path| path.as_str()).strip_prefix(&prefix).unwrap_or("/");
    let path = format!("{}{rest}", SERVICES[service].path);
    let gate = gates.of(&shared.read().unwrap(), service, port, request.method(), &path);
    pass(gate, service, port, request, path).await
}

/// The downloads service of the current release, for apps that know no planner release.
async fn offline(State(shared): State<Shared>, Extension(gates): Extension<Arc<Gates>>, request: Request) -> Response {
    let service = SERVICES.iter().position(|service| service.name == "downloads").expect("a downloads service");
    let path = request.uri().path_and_query().map_or("", |path| path.as_str());
    let path = path.strip_prefix("/planner-offline").unwrap_or("/").to_string();
    let found = {
        let view = shared.read().unwrap();
        let port = view.current.as_ref().and_then(|current| port(&view, &current.planner, "downloads"));
        port.map(|port| (port, gates.of(&view, service, port, request.method(), &path)))
    };
    let Some((port, gate)) = found else {
        return (StatusCode::SERVICE_UNAVAILABLE, "The downloads of the current release do not run.").into_response();
    };
    pass(gate, service, port, request, path).await
}

/// Forward `request` to `path` of the service `service` at `port` once it has a slot of `gate`, as a
/// shape request when `shape`; 429 when its client already has [`gate::QUEUE`] requests waiting.
async fn pass((gate, shape): (Arc<Gate>, bool), service: usize, port: u16, request: Request, path: String) -> Response {
    let Some(slot) = gate.enter(client(&request), shape).await else {
        let message = "This address has too many requests waiting. Try again shortly.";
        let headers = [(header::RETRY_AFTER, "1")];
        return (StatusCode::TOO_MANY_REQUESTS, headers, Json(json!({"code": "busy", "message": message})))
            .into_response();
    };
    let answer = match SERVICES[service].cancels {
        true => forward(port, request, &path).await,
        // The service works on after its client leaves, so its slots stay taken until it starts its
        // answer.
        false => tokio::spawn(async move {
            let answer = forward(port, request, &path).await;
            drop(slot);
            answer
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string())),
    };
    // A service that starts again no longer answers at its port.
    answer.unwrap_or_else(|e| busy(&format!("The service does not answer: {e}. Try again shortly.")))
}

/// Who sends `request`, by [`gate::client`]. Behind a proxy on this machine, such as Caddy on the
/// VPS, it is the last address of `X-Forwarded-For`: Caddy appends the address of its peer, and
/// replaces the header of a peer that it does not trust. Only a proxy reaches a follower of an R2
/// target, which listens on loopback.
fn client(request: &Request) -> IpAddr {
    let peer = request.extensions().get::<ConnectInfo<SocketAddr>>().map(|info| info.0.ip());
    let peer = peer.unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    let forwarded = || {
        let header = request.headers().get_all("x-forwarded-for").iter().next_back()?.to_str().ok()?;
        header.rsplit(',').next()?.trim().parse().ok()
    };
    gate::client(match peer.is_loopback() {
        true => forwarded().unwrap_or(peer),
        false => peer,
    })
}

/// 503 with the code `busy`, which clients answer with a retry.
fn busy(message: &str) -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"code": "busy", "message": message}))).into_response()
}

async fn pointer(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Response {
    let key = uri.path().trim_start_matches('/');
    let bytes = shared.read().unwrap().current.as_ref().map(|current| current.pointers.get(key).cloned());
    let bytes = match bytes {
        None => return (StatusCode::SERVICE_UNAVAILABLE, "The target serves no release yet.").into_response(),
        Some(None) => return (StatusCode::NOT_FOUND, "The release has no device catalogue.").into_response(),
        Some(Some(bytes)) => bytes,
    };
    let bytes = match key {
        PLANNER => {
            let host = headers.get(header::HOST).and_then(|host| host.to_str().ok());
            let Some(host) =
                host.filter(|host| !host.contains('@') && host.parse::<axum::http::uri::Authority>().is_ok())
            else {
                return (StatusCode::BAD_REQUEST, "The request names no host.").into_response();
            };
            match local(&bytes, &format!("http://{host}")) {
                Ok(bytes) => bytes,
                Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
            }
        }
        _ => bytes,
    };
    ([(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "no-store")], bytes).into_response()
}

/// The planner pointer `bytes` with each string that starts with one of its `origins` starting
/// with `origin` instead: the origin at which the client reached `obc data serve`.
fn local(bytes: &[u8], origin: &str) -> Result<Vec<u8>, String> {
    fn replace(value: &mut Value, origins: &[String], origin: &str) {
        match value {
            Value::String(text) => {
                let rest = origins.iter().find_map(|from| {
                    text.strip_prefix(from.as_str()).filter(|rest| rest.is_empty() || rest.starts_with('/'))
                });
                if let Some(rest) = rest {
                    *text = format!("{origin}{rest}");
                }
            }
            Value::Array(values) => values.iter_mut().for_each(|value| replace(value, origins, origin)),
            Value::Object(values) => values.values_mut().for_each(|value| replace(value, origins, origin)),
            _ => {}
        }
    }
    let mut pointer: Value = serde_json::from_slice(bytes).map_err(|e| format!("{PLANNER}: {e}"))?;
    let origins = pointer["origins"].as_object().ok_or(format!("{PLANNER} has no origins"))?;
    let origins: Vec<String> = origins.values().filter_map(|from| from.as_str().map(String::from)).collect();
    replace(&mut pointer, &origins, origin);
    serde_json::to_vec(&pointer).map_err(|e| e.to_string())
}

async fn forward_all(State(port): State<u16>, request: Request) -> Response {
    let path = request.uri().path_and_query().map_or("/", |path| path.as_str()).to_string();
    forward(port, request, &path).await.unwrap_or_else(|e| (StatusCode::BAD_GATEWAY, e).into_response())
}

/// Send `request` to the server at `port` of this machine, with the path and query `path` and the
/// same host.
async fn forward(port: u16, mut request: Request, path: &str) -> Result<Response, String> {
    let answer = async {
        *request.uri_mut() = path.parse().map_err(|e| format!("{path}: {e}"))?;
        // The CORS layer answers the browser: a service that checks the origin itself sees none.
        request.headers_mut().remove(header::ORIGIN);
        let stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.map_err(|e| e.to_string())?;
        let (mut sender, connection) =
            hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.map_err(|e| e.to_string())?;
        tokio::spawn(connection);
        sender.send_request(request).await.map_err(|e| e.to_string())
    };
    answer.await.map(|response| response.map(Body::new))
}

#[cfg(test)]
mod tests {
    use axum::extract::Request;

    use super::*;
    use crate::store::tests::Scratch;

    /// Serve `router` on a free port of this machine, and give the port.
    fn listen(runtime: &tokio::runtime::Runtime, router: Router) -> u16 {
        let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let service = router.into_make_service_with_connect_info::<SocketAddr>();
        runtime.spawn(async move { axum::serve(listener, service).await.unwrap() });
        port
    }

    /// A server that answers with what it received.
    fn echo(request: Request) -> std::future::Ready<String> {
        let origin = request.headers().get(header::ORIGIN).map(|origin| origin.to_str().unwrap().to_string());
        let host = request.headers()[header::HOST].to_str().unwrap().to_string();
        std::future::ready(format!("{} {} host={host} origin={origin:?}", request.method(), request.uri()))
    }

    #[test]
    fn clients_reach_each_planner_release_by_its_id_and_the_target_at_the_origin_of_the_request() {
        let scratch = Scratch::new("serve-http");
        for key in POINTERS {
            let path = scratch.0.join(key);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"stale").unwrap();
        }
        std::fs::create_dir_all(scratch.0.join("objects")).unwrap();
        std::fs::write(scratch.0.join("objects/abc"), b"0123456789").unwrap();
        let folder = format!("releases/{}/maps", "f".repeat(64));
        std::fs::create_dir_all(scratch.0.join(&folder)).unwrap();
        std::fs::write(scratch.0.join(&folder).join("basemap.json"), b"{}").unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let upstream = listen(&runtime, Router::new().fallback(echo));
        let planner = "a".repeat(64);
        let pointer = format!(
            r#"{{"format":1,"origins":{{"api_origin":"https://releases.example","tiles_origin":"https://tiles.example"}},
            "active":{{"id":"{planner}","routing":"https://releases.example/planner-api/releases/{planner}/routing",
            "basemap":"https://tiles.example/releases/{planner}/basemap.json","attribution":"https://osm.example/copyright",
            "layers":{{"snow":"https://tiles.example/releases/{planner}/snow.json"}},"other":"https://tiles.example.net/x"}}}}"#
        );
        let current = Served {
            id: "b".repeat(64),
            planner: planner.clone(),
            document: crate::release::File { key: String::new(), size: 0, sha256: String::new() },
            pointers: [(POINTERS[0].into(), b"{}".to_vec()), (PLANNER.into(), pointer.clone().into())].into(),
            formats: BTreeMap::new(),
        };
        let ready = Planner { status: Status::Ready, ports: [Some(upstream); 3] };
        let view = View { current: Some(current), planners: [(planner.clone(), ready)].into() };
        let version = Version {
            commit: Some("c".repeat(40)),
            formats: [("planner/routing".into(), 9)].into(),
            manifest: 1,
            grids: Vec::new(),
        };
        let port = listen(
            &runtime,
            router(Arc::new(RwLock::new(view)), Some((&scratch.0, upstream)), version.clone(), [1; 3]),
        );
        let origin = format!("http://127.0.0.1:{port}");
        let agent: ureq::Agent = ureq::Agent::config_builder().proxy(None).http_status_as_error(false).build().into();
        let text = |mut response: axum::http::Response<ureq::Body>| response.body_mut().read_to_string().unwrap();

        let catalog: Value =
            serde_json::from_str(&text(agent.get(format!("{origin}/{PLANNER}")).call().unwrap())).unwrap();
        assert_eq!(catalog["origins"]["api_origin"], origin);
        assert_eq!(catalog["active"]["routing"], format!("{origin}/planner-api/releases/{planner}/routing"));
        assert_eq!(catalog["active"]["layers"]["snow"], format!("{origin}/releases/{planner}/snow.json"));
        assert_eq!(catalog["active"]["attribution"], "https://osm.example/copyright", "no origin of the pointer");
        assert_eq!(catalog["active"]["other"], "https://tiles.example.net/x", "another host");
        let phone = local(pointer.as_bytes(), "http://phone.test:8710").unwrap();
        let phone: Value = serde_json::from_slice(&phone).unwrap();
        assert_eq!(phone["active"]["basemap"], format!("http://phone.test:8710/releases/{planner}/basemap.json"));

        let answered = text(agent.get(format!("{origin}/planner-api/version")).call().unwrap());
        assert_eq!(serde_json::from_str::<Version>(&answered).unwrap(), version);
        let api = format!("{origin}/planner-api/releases/{planner}");
        let routed = agent.post(format!("{api}/routing/v1/route?x=1")).header("Origin", "http://localhost:5173");
        let routed = routed.send("{}").unwrap();
        assert_eq!(routed.headers()["access-control-allow-origin"], "*");
        assert_eq!(text(routed), format!("POST /v1/route?x=1 host=127.0.0.1:{port} origin=None"));
        let searched = text(agent.post(format!("{api}/search/query")).send("{}").unwrap());
        assert!(searched.starts_with("POST /api/planner-search/query "), "{searched}");
        let other = agent.get(format!("{origin}/planner-api/releases/{}/routing/health", "c".repeat(64))).call();
        assert_eq!(other.unwrap().status(), 404, "only a planner release that answers has an API");

        let range = agent.get(format!("{origin}/objects/abc")).header("Range", "bytes=2-4").call().unwrap();
        assert_eq!((range.status().as_u16(), text(range)), (206, "234".to_string()));
        let named = agent.get(format!("{origin}/{folder}/basemap.json")).call().unwrap();
        assert_eq!(text(named), "{}", "a named file of a folder is a file of the target");
        let tiles = text(agent.get(format!("{origin}/releases/{planner}/basemap.json")).call().unwrap());
        assert_eq!(tiles, format!("GET /releases/{planner}/basemap.json host=127.0.0.1:{port} origin=None"));
        assert_eq!(text(agent.get(format!("{origin}/cell-catalog/catalog.json")).call().unwrap()), "{}");
    }

    #[test]
    fn riders_keep_their_answers_while_fifty_addresses_flood_the_routing_service_with_heavy_requests() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::time::{Duration, Instant};

        // A flooding request holds a worker for `HEAVY`, a rider's for 1 ms.
        const HEAVY: Duration = Duration::from_millis(30);
        const ADDRESSES: u8 = 50;
        let runtime = tokio::runtime::Runtime::new().unwrap();
        // The rules of the routing service with 2 workers: a request waits up to 1 s for a worker,
        // and a call other than a route, a shape, gets at most half of them. The body names the
        // milliseconds of the work.
        let (workers, shapes) = (Arc::new(tokio::sync::Semaphore::new(2)), Arc::new(tokio::sync::Semaphore::new(1)));
        let service = Router::new().fallback(move |uri: Uri, body: String| {
            let (workers, shapes) = (workers.clone(), shapes.clone());
            async move {
                let work = async {
                    let _shape = match uri.path() == "/v1/route" {
                        true => None,
                        false => Some(shapes.acquire().await.unwrap()),
                    };
                    let _worker = workers.acquire().await.unwrap();
                    tokio::time::sleep(Duration::from_millis(body.parse().unwrap())).await;
                };
                match tokio::time::timeout(Duration::from_secs(1), work).await {
                    Ok(()) => StatusCode::OK,
                    Err(_) => StatusCode::SERVICE_UNAVAILABLE,
                }
            }
        });
        let upstream = listen(&runtime, service);
        let planner = "a".repeat(64);
        let ready = Planner { status: Status::Ready, ports: [Some(upstream); 3] };
        let view = View { current: None, planners: [(planner.clone(), ready)].into() };
        let port = listen(&runtime, router(Arc::new(RwLock::new(view)), None, Version::default(), [2; 3]));
        let api = format!("http://127.0.0.1:{port}/planner-api/releases/{planner}/routing/v1");
        // Each thread keeps its connection; a request that hangs fails the test.
        let agent = || -> ureq::Agent {
            let config = ureq::Agent::config_builder().proxy(None).http_status_as_error(false);
            config.timeout_global(Some(Duration::from_secs(10))).build().into()
        };
        // The status of a call, or 0 when its connection failed.
        let send = |agent: &ureq::Agent, call: &str, client: &str, work: Duration| -> (u16, Duration) {
            let start = Instant::now();
            let request =
                agent.post(format!("{api}/{call}")).header("X-Forwarded-For", format!("198.51.100.7, {client}"));
            (request.send(work.as_millis().to_string()).map_or(0, |answer| answer.status().as_u16()), start.elapsed())
        };

        let (stop, over, served) = (AtomicBool::new(false), AtomicUsize::new(0), AtomicUsize::new(0));
        let (send, stop, over, served) = (&send, &stop, &over, &served);
        let (worked, answers) = std::thread::scope(|scope| {
            // The first address keeps more requests waiting than it may; every other one keeps one.
            // Half send routes, half shapes, spelled so that a match on `shape` misses them.
            for address in 1..=ADDRESSES {
                let call = if address % 2 == 0 { "route" } else { "%73hape" };
                let threads = if address == 1 { gate::QUEUE + 4 } else { 1 };
                for _ in 0..threads {
                    scope.spawn(move || {
                        let (agent, client) = (agent(), format!("192.0.2.{address}"));
                        let mut rounds = if address > 1 { 2 } else { 0 };
                        while !stop.load(Ordering::Relaxed) {
                            match send(&agent, call, &client, HEAVY).0 {
                                429 => {
                                    over.fetch_add(1, Ordering::Relaxed);
                                    std::thread::sleep(Duration::from_millis(10));
                                }
                                // The follower closes a connection whose request it refuses unread.
                                0 => {}
                                200 if rounds > 0 => {
                                    rounds -= 1;
                                    served.fetch_add(usize::from(rounds == 0), Ordering::Relaxed);
                                }
                                _ => {}
                            }
                        }
                    });
                }
            }
            // Each flooding address has worked twice, longer than a rider will, so the flood holds
            // every turn of the clients that worked less.
            let deadline = Instant::now() + Duration::from_secs(10);
            while served.load(Ordering::Relaxed) < usize::from(ADDRESSES) - 1 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            let worked = served.load(Ordering::Relaxed) == usize::from(ADDRESSES) - 1;
            let riders: Vec<_> = (1..=3)
                .map(|rider| {
                    scope.spawn(move || {
                        let (agent, client) = (agent(), format!("203.0.113.{rider}"));
                        let calls = ["route", "shape"].into_iter().cycle().take(6);
                        calls.map(|call| send(&agent, call, &client, Duration::from_millis(1))).collect::<Vec<_>>()
                    })
                })
                .collect();
            let answers: Vec<_> = riders.into_iter().map(|rider| rider.join()).collect();
            stop.store(true, Ordering::Relaxed);
            (worked, answers)
        });
        assert!(worked, "each flooding address works twice before the riders come");
        let answers: Vec<(u16, Duration)> = answers.into_iter().flat_map(|rider| rider.unwrap()).collect();
        assert_eq!(answers.iter().map(|answer| answer.0).collect::<Vec<_>>(), [200; 18], "each rider request answers");
        // In turns of requests, a rider's shape would wait behind one of each address that sends shapes:
        // 0.75 s.
        // In turns of work, it waits for one heavy request to end, here with room for a slow machine.
        let slowest = answers.iter().map(|answer| answer.1).max().unwrap();
        assert!(slowest < 10 * HEAVY, "a rider waits {slowest:?}");
        assert!(over.load(Ordering::Relaxed) > 0, "an address with a full queue is over its limit");
    }
}
