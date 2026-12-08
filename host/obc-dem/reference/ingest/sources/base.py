"""What every adapter is: the manifest facts, and a way to obtain rasters for a box.

Every request in the registry goes through `with_retry`, so one rule covers all of them: a
dropped connection, a 408, a 429, a 5xx, an OWS code of `SERVER_FAULTS` and a TIFF that does
not decode are retried; every other 4xx is the server's final answer and is refused at once,
with its body, because that body is the only thing that says what happened.

Two rules hold a credential. A refusal quotes what came off the wire, and a URL with a
token in it is a URL with a secret in it, so every message goes through `redact` first and
a keyed request is labelled by its source and box rather than by its URL. And a credential
is sent to the row's own hosts only: an index that names a download elsewhere is refused,
and a redirect that leaves the host loses the `Authorization` header.
"""

import base64
import fcntl
import gzip
import hashlib
import http.client
import io
import os
import shutil
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from threading import Event

import rasterio
from rasterio.crs import CRS
from rasterio.errors import RasterioError

from ..lattice import Refuse

sys.path.insert(0, str(Path(__file__).resolve().parents[5] / "tools"))
try:
    import refusal
finally:
    sys.path.pop(0)

HTTP_TIMEOUT = 300


def registry(key: str) -> dict:
    """The row `dtm-<key>` of data/sources.toml, the one home of a model's credit and box.

    It is read when a fact of it is asked, not when the rows load: the merge step loads the
    rows, takes the credit from its request and so reads no registry.
    """

    sys.path.insert(0, str(Path(__file__).resolve().parents[5] / "tools"))
    try:
        import data_registry
    finally:
        sys.path.pop(0)
    return data_registry.SOURCES[f"dtm-{key}"]

# What one member of a delivered archive may weigh unpacked. A national DEM tile is
# megabytes and an ELVIS order's largest file is gigabytes; nothing legitimate reaches
# this, and a zip that claims to is not a delivery.
MAX_MEMBER_BYTES = 16 << 30

# The first four bytes of a TIFF and of a BigTIFF, either byte order. A portal that answers an
# error or a login page with a 200 sends something else.
TIFF_MAGIC = (b"II*\x00", b"MM\x00*", b"II+\x00", b"MM\x00+")

# What the tail can open. A GeoTIFF carries its own CRS; an ESRI ASCII grid states its
# origin and its step and never its CRS, so a row published or delivered as one names the
# grid in `grid_epsg` and `placed` writes the `.prj` that format keeps a CRS in. An XYZ
# grid carries none either and GDAL reads no sidecar for it, so the tail takes the row's
# grid as its CRS directly.
RASTER_SUFFIXES = {".tif", ".tiff"}
GRID_SUFFIXES = {".asc"}
XYZ_SUFFIXES = {".xyz"}
READABLE = RASTER_SUFFIXES | GRID_SUFFIXES | XYZ_SUFFIXES

# How long to wait before each retry. A service drops the occasional request and one box
# pulls hundreds, so the first failure is never the answer.
# A country run is days of requests, and a public service that is restarted or briefly
# overloaded answers 5xx for minutes, not seconds: the delays add up to twelve and a half.
RETRY_DELAYS = (5, 30, 120, 600)
# A few files or boxes of a fetch are a hole in a server's data, such as two adjacent squares
# that Slovenia does not publish. More can be a server that lost its storage, so the run stops
# and a person looks.
MOST_MISSING = 4
# OWS exception codes that name a fault of the server, whatever status they ride on.
SERVER_FAULTS = (b"NoApplicableCode", b"LayerNotDefined")

# The orthometric height systems the registry knows. A row has to name one of them, or carry a
# `summit` that the prepare checks: the archive is orthometric metres and the bakery holds the
# reference against Copernicus on EGM2008, so a datum nobody recognised is a refusal and not a
# footnote. Add a name here when a new source's agency documents an orthometric system.
ORTHOMETRIC = (
    "LN02", "LHN95", "NGF-IGN69", "NAVD88", "NN2000", "REDNAP", "NAP",
    "Ordnance Datum Newlyn", "EVRF2000", "CGVD2013", "NZVD2016", "DHHN2016", "DHHN92",
    "DVR90", "RH2000", "N2000", "AHD", "m s.l.m.", "EGM2008", "Bpv", "PL-KRON86-NH",
    "ISH2004", "SVS2000",
)

# What an ellipsoidal height is called. It stands tens of metres from an orthometric one,
# which is the size of a lift, so a row that names one is refused rather than converted.
ELLIPSOIDAL = ("ellipsoid", "wgs84 h", "wgs 84 h", "nad83 h", "grs80 h")


def secrets() -> tuple[str, ...]:
    """Every credential the environment holds, and every form it travels in, longest first.

    The whole `OBC_REFERENCE_*` namespace is read, not one row's variables, because a
    message is redacted wherever it comes from and a token is a token, however short.

    A token rides in a URL, so a server that echoes the request echoes it **encoded**: a
    credential with a `/` or a `=` in it comes back percent-escaped and would not match
    its own plain form. Both escapings `urlencode` can produce are therefore redacted as
    well, and the longest form is replaced first so no partial match is left behind.
    """

    held = set()
    for name, value in os.environ.items():
        if not name.startswith("OBC_REFERENCE_"):
            continue
        value = value.strip()
        if value:
            held.update({value, urllib.parse.quote(value, safe=""),
                         urllib.parse.quote_plus(value)})
    return tuple(sorted(held, key=len, reverse=True))


def redact(text: str) -> str:
    """One message with every credential taken out of it.

    A service answers a 403 by quoting the request it refused, so nothing that came off
    the wire reaches a refusal until it has been through here.
    """

    for secret in secrets():
        text = text.replace(secret, "<redacted>")
    return text


def host_of(url: str) -> str:
    return urllib.parse.urlsplit(url).hostname or ""


def inside(url: str, suffix: str) -> bool:
    """Whether a URL's host is that host or one under it."""

    host = host_of(url)
    return host == suffix or host.endswith("." + suffix)


class DropAuthOnRedirect(urllib.request.HTTPRedirectHandler):
    """A redirect to another host, or from https to http, does not carry the credential with it.

    urllib copies a request's headers onto the redirect it follows, so an `Authorization`
    or a session `Cookie` header follows a `Location` anywhere. A portal that redirects a
    download to a content network would hand that network the password or the session.
    """

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        onward = super().redirect_request(req, fp, code, msg, headers, newurl)
        left_https = req.full_url.startswith("https://") and not newurl.startswith("https://")
        if onward is not None and (host_of(newurl) != host_of(req.full_url) or left_https):
            onward.headers = {name: value for name, value in onward.headers.items()
                              if name.lower() not in ("authorization", "cookie")}
        return onward


# One name for every request, also GDAL's: a gateway can rate a client it does not know as a bot,
# and Defra allows a bot a twentieth of what it allows an automated service.
USER_AGENT = "OpenBikeComputer-terrain-prepare/1 (+https://openbikecomputer.com)"
OPENER = urllib.request.build_opener(DropAuthOnRedirect)
OPENER.addheaders = [("User-Agent", USER_AGENT)]


def gzipped(headers) -> bool:
    """Whether a response came gzipped; `x-gzip` is the old name of the same coding."""

    return (headers.get("Content-Encoding") or "").strip().lower() in ("gzip", "x-gzip")


class Stopped(Refuse):
    """A server that refused the client itself, such as a gateway's 429: a retry makes it worse."""


def with_retry(attempt, what: str, absent=(), gone=(), stop=()):
    """Run one request, retrying what is worth retrying and refusing what is not.

    `absent` is the set of status codes that mean "there is nothing here", which for a
    grid of tiles is a coverage edge rather than a fault; those come back as `None`. `gone` is
    the set of status codes that also come back as `None`, but only after every retry. `stop` is
    the set of status codes that raise `Stopped` at once.
    """

    for delay in (*RETRY_DELAYS, None):
        try:
            return attempt()
        except urllib.error.HTTPError as error:
            if error.code in absent:
                return None
            # Far enough for the quoted head and for an OWS exception code, which stands
            # at the top of the report; the rest of a server-controlled body is not read.
            raw = error.read(64 * 1024)
            # A server that gzips by content type gzips its exception report too.
            if error.headers is not None and gzipped(error.headers):
                try:
                    raw = zlib.decompressobj(wbits=31).decompress(raw, 64 * 1024)
                except zlib.error:
                    pass
            body = raw[:400].decode("utf-8", "replace").replace("\n", " ").strip()
            if error.code in stop:
                raise Stopped(redact(f"{what}: HTTP {error.code} — {body}")) from error
            # Some faults of a server ride on a 4xx: the LGL WCS sends `NoApplicableCode` as a
            # 404 while it is overloaded, and the IGN WMS sends a 408 while it is busy and,
            # from some of its nodes, `LayerNotDefined` for a layer of its capabilities. So
            # they are retried like a 5xx, and only a 4xx that names the request's fault is
            # final.
            if (error.code != 408 and error.code < 500 and error.code not in gone
                    and not any(code in raw for code in SERVER_FAULTS)):
                raise Refuse(redact(f"{what}: HTTP {error.code} — {body}")) from error
            if delay is None and error.code in gone and not any(code in raw for code in SERVER_FAULTS):
                return None
            if delay is None:
                raise Refuse(redact(f"{what}: HTTP {error.code} after {len(RETRY_DELAYS)} "
                                    f"retries — {body}")) from error
        # A body the server cuts short raises `IncompleteRead`, which is not an `OSError`.
        except (urllib.error.URLError, http.client.IncompleteRead, TimeoutError,
                OSError) as error:
            if delay is None:
                raise Refuse(redact(f"{what}: {type(error).__name__}: {error}")) from error
        time.sleep(delay)
    raise AssertionError("unreachable")


def decode_tiff(raster: bytes | Path) -> None:
    """Read every block of a TIFF, given as its bytes or its path; anything else is left alone.

    A server can answer a 200 with a whole body that opens but holds a truncated tile, and only
    the read of that tile fails. The failure is an `OSError`, so `with_retry` retries it like any
    other fault of the server.
    """

    if isinstance(raster, bytes):
        head, raster = raster[:4], io.BytesIO(raster)
    else:
        with raster.open("rb") as handle:
            head = handle.read(4)
    if head not in TIFF_MAGIC:
        return
    try:
        with rasterio.open(raster) as src:
            for _, window in src.block_windows():
                src.read(window=window)
    except RasterioError as error:
        # The error itself says only "Read failed"; the GDAL error it comes from names the block.
        raise OSError(f"the TIFF does not decode: {error.__cause__ or error}") from error


# The keys of an ESRI ASCII grid header, one of which starts the file.
ASC_KEYS = (b"ncols", b"nrows", b"xllcorner", b"yllcorner", b"xllcenter", b"yllcenter", b"cellsize")


def check_format(part: Path, name: str) -> None:
    """Refuse a download that is not the format its name says, as an `OSError` that `with_retry`
    retries.

    A server that is down can answer every file with an HTML page and a 200, which Thuringia does.
    A zip and a TIFF start with their magic bytes, and an ESRI ASCII grid with a key of its header.
    An XYZ grid may start with a header line, so only an empty body, a page and a JSON error fail.
    """

    suffix = Path(name).suffix.lower()
    with part.open("rb") as handle:
        head = handle.read(64)
    if suffix == ".zip":
        ok = head.startswith((b"PK\x03\x04", b"PK\x05\x06"))
    elif suffix in RASTER_SUFFIXES:
        ok = head.startswith(TIFF_MAGIC)
    elif suffix in XYZ_SUFFIXES:
        ok = head.lstrip()[:1] not in (b"", b"<", b"{")
    elif suffix in GRID_SUFFIXES:
        words = head.lower().split()
        ok = bool(words) and words[0] in ASC_KEYS
    else:
        return
    if not ok:
        sent = head.decode("utf-8", "replace").replace("\n", " ").strip()
        raise OSError(f"{name}: the server sent `{sent}`, not a {suffix} file")


def each(one, items, workers: int) -> list:
    """`one(item)` of each item, in order, `workers` at a time.

    A server that is down fails each request after the whole retry ladder, and a block can need
    hundreds of them. So the first failure starts no further item, the items in flight end their
    own ladders, and the failure is raised before any skipped item is read.
    """

    failed = Event()

    def guarded(item):
        if failed.is_set():
            return None
        try:
            return one(item)
        except BaseException:
            failed.set()
            raise

    with ThreadPoolExecutor(max_workers=workers) as pool:
        return list(pool.map(guarded, items))


def pace(folder: Path, gap: float) -> None:
    """Wait until `gap` seconds have passed since any block of the prepare started a request in
    `folder`, then mark this start. The blocks are separate processes, so a file lock orders them."""

    folder.mkdir(parents=True, exist_ok=True)
    asked = folder / "asked"
    with (folder / "pace").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if asked.exists():
            # At most `gap`: a clock that stepped back must not stall every block.
            time.sleep(min(gap, max(0.0, asked.stat().st_mtime + gap - time.time())))
        asked.touch()


def http_get(url: str, headers=None, what: str | None = None, data: bytes | None = None,
             check=None, turn=None) -> bytes:
    """One response body, whole; a POST of `data` when it is given.

    `what` is what a refusal calls this request. A keyed service reads its token out of
    the URL, so the URL is not it. `check` runs on the body inside the retry. `turn` runs before
    each attempt, a retry too, so a paced server gets no request between two turns. The request
    asks for gzip, which some WCS servers apply to a raster too.
    """

    def once():
        if turn:
            turn()
        asked = {"Accept-Encoding": "gzip", **(headers or {})}
        request = urllib.request.Request(url, data=data, headers=asked)
        with OPENER.open(request, timeout=HTTP_TIMEOUT) as response:
            body = response.read()
            if gzipped(response.headers):
                try:
                    body = gzip.decompress(body)
                # A stream cut short is an `EOFError`, which the retry would not catch.
                except (EOFError, zlib.error) as error:
                    raise OSError(f"the gzip body does not decode: {error}") from error
        if check:
            check(body)
        return body

    return with_retry(once, what or url)


def http_download(url: str, path: Path, optional: bool = False, headers=None,
                  what: str | None = None, listed: bool = False, relink=None, stop=()) -> Path | None:
    """Stream one file to disk, which is how a bulk product of several gigabytes arrives.

    The bytes land beside the name and are moved onto it at the end, so a download that
    was cut short is never mistaken for a complete one by the next run. `optional` turns a
    404 into absence, which is what a grid square outside its state is. `listed` is a file that
    a catalogue names: its 404 is retried like a fault, and only then is absence. `relink` gives
    the URL of each attempt after the first, for a link that answers one request only. `stop` is
    as in `with_retry`.
    """

    if path.exists():
        return path
    path.parent.mkdir(parents=True, exist_ok=True)
    part = path.with_name(path.name + ".part")
    attempts = 0

    def once():
        nonlocal attempts
        attempts += 1
        target = relink() if relink and attempts > 1 else url
        request = urllib.request.Request(target, headers=headers or {})
        with OPENER.open(request, timeout=HTTP_TIMEOUT) as response:
            total = int(response.headers.get("Content-Length") or 0)
            done = 0
            with part.open("wb") as handle:
                while chunk := response.read(1 << 20):
                    handle.write(chunk)
                    done += len(chunk)
                    if total:
                        print(f"\r    {path.name}: {done / total:.0%} of {total / 1e6:.0f} MB",
                              end="", flush=True)
            # A connection that closes early ends the read without an error; it is retried.
            if total and done != total:
                raise OSError(f"{path.name}: {done} of the {total} bytes the server announced")
        if total:
            print()
        check_format(part, path.name)
        decode_tiff(part)
        os.replace(part, path)
        return path

    try:
        return with_retry(once, what or url, absent=(404,) if optional else (), gone=(404,) if listed else (),
                          stop=stop)
    finally:
        part.unlink(missing_ok=True)


def digest_of(path: Path) -> str:
    """The sha256 of one file's bytes, read in blocks because a delivery is large."""

    reader = hashlib.sha256()
    with path.open("rb") as handle:
        while chunk := handle.read(1 << 20):
            reader.update(chunk)
    return reader.hexdigest()


def inflate(bundle, member: str, archive: Path, handle=None) -> None:
    """One member of an archive streamed through its CRC check and the size cap, into `handle`
    when one is given."""

    inflated = 0
    with bundle.open(member) as source:
        while chunk := source.read(1 << 20):
            inflated += len(chunk)
            if inflated > MAX_MEMBER_BYTES:
                raise Refuse(f"{archive}: the member `{member}` is over "
                             f"{MAX_MEMBER_BYTES >> 30} GiB unpacked, which is not a "
                             "tile; this is not the delivery the registry expected")
            if handle:
                handle.write(chunk)


def extract(bundle, member: str, target: Path, archive: Path) -> None:
    """One member of an archive, streamed to disk and never silently a different file.

    The bytes are streamed rather than read whole, because a member can be gigabytes, and
    they land beside the name so a cut-short extraction is not mistaken for a complete
    one. A target that is already there has to be the same file: a delivery re-issued
    under an old name is the one case that must not pass unnoticed.
    """

    target.parent.mkdir(parents=True, exist_ok=True)
    part = target.with_name(target.name + ".part")
    try:
        with part.open("wb") as handle:
            inflate(bundle, member, archive, handle)
        if target.exists():
            if digest_of(target) != digest_of(part):
                raise Refuse(f"{target} is already there and is not the `{member}` inside "
                             f"{archive}; delete it and run again")
            return
        os.replace(part, target)
    finally:
        part.unlink(missing_ok=True)


def unpack(archive: Path, into: Path, suffixes=RASTER_SUFFIXES, sidecars=(".prj",),
           optional: bool = False) -> list[Path | str]:
    """The rasters inside a downloaded or delivered archive, extracted once.

    A bulk product and a portal order both arrive as a zip of tiles. Only the rasters and
    the files one needs beside it are taken out, each at the path it has inside the archive
    so two tiles of the same name cannot collide, and a member that names a path outside
    the directory is refused rather than written. An XYZ grid is not taken out: GDAL reads
    it in the zip through its `/vsizip/` path, a string, because its text is about nine times
    the zip and writing it out makes the disk the limit of a run. `sidecars` are extracted and not
    returned: a `.prj` is where an ESRI ASCII grid keeps the CRS its own format cannot.

    A zip inside the zip is only a problem when this level holds no raster of its own: an
    order that ships its documents as `metadata/docs.zip` beside the DEM is an ordinary
    delivery, and refusing it would be refusing the data over the paperwork.

    `optional` is for a grid of files at a state's edge: Baden-Württemberg publishes a zip
    for a square it has no heights for, holding the paperwork alone, and that is a coverage
    edge rather than a delivery that went wrong.
    """

    rasters, nested = [], []
    with zipfile.ZipFile(archive) as bundle:
        for member in bundle.namelist():
            suffix = Path(member).suffix.lower()
            if suffix == ".zip":
                nested.append(member)
                continue
            if suffix not in set(suffixes) | set(sidecars):
                continue
            if Path(member).is_absolute() or ".." in Path(member).parts:
                raise Refuse(f"{archive}: the member `{member}` reaches outside {into}")
            if suffix in XYZ_SUFFIXES and suffix in suffixes:
                # GDAL checks no CRC, so the member passes Python's check once, to nowhere.
                inflate(bundle, member, archive)
                # The double slash after `/vsizip/` is how GDAL tells an absolute archive path,
                # and GDAL lists a member that old tools wrote with backslashes under slashes.
                inside = member.replace("\\", "/")
                rasters.append(f"/vsizip/{archive.resolve()}/{inside}")
                continue
            target = into / member
            extract(bundle, member, target, archive)
            if suffix in suffixes:
                rasters.append(target)
    if not rasters and nested:
        raise Refuse(f"{archive}: it holds no raster of its own, only another archive, "
                     f"`{nested[0]}`. Unpack that one yourself and pass the directory it is "
                     "in: a zip inside a zip is not a delivery shape the registry reads")
    if not rasters and not optional:
        raise Refuse(f"{archive}: holds no raster; it is not what the registry expected")
    return sorted(rasters, key=Path)


def placed(path: Path, source, into: Path) -> Path:
    """One raster the tail can place, and the `.prj` an ESRI ASCII grid arrives without.

    ESRI ASCII states a grid's origin and its step and never its CRS, so a row published
    or delivered as one names the grid and the CRS goes beside the file, which is where
    that format keeps it. A `.prj` the portal shipped is used as it is.

    The CRS is never written into a delivery directory: what the owner downloaded stays
    as the portal left it. So a grid that is not already in the work directory is copied
    there under its own digest, which is also what lets a re-issued grid of the same name
    land. A grid the adapter fetched is already in the work directory and is not copied.
    """

    if Path(path).suffix.lower() not in GRID_SUFFIXES:
        return path
    if path.with_suffix(".prj").exists():
        return path
    if source.grid_epsg is None:
        raise Refuse(f"{path}: an ESRI ASCII grid names no CRS and `{source.key}` states no "
                     "grid for one; put the portal's .prj beside it")
    if into.resolve() not in path.resolve().parents:
        into.mkdir(parents=True, exist_ok=True)
        copy = into / f"{path.stem}-{digest_of(path)[:12]}{path.suffix}"
        if not copy.exists():
            shutil.copy2(path, copy)
        path = copy
    path.with_suffix(".prj").write_text(CRS.from_epsg(source.grid_epsg).to_wkt(),
                                       encoding="utf-8")
    return path


class Credential:
    """What a portal wants before it answers, read from the environment and never argv.

    These portals read a key out of the URL or out of an `Authorization` header, so a
    credential is one of two shapes: a `param` that `OBC_REFERENCE_<KEY>_TOKEN` becomes,
    or HTTP Basic from `OBC_REFERENCE_<KEY>_USER` and `_PASSWORD`. Either way the secret
    is in the environment, because argv is readable by every process on the box.
    """

    def __init__(self, key: str, param: str | None = None):
        prefix = f"OBC_REFERENCE_{key.upper().replace('-', '_')}"
        self.param = param
        self.variables = ((f"{prefix}_TOKEN",) if param
                          else (f"{prefix}_USER", f"{prefix}_PASSWORD"))

    @property
    def names(self) -> str:
        return " and ".join(self.variables)

    def values(self) -> tuple[str, ...]:
        return tuple(os.environ.get(name, "").strip() for name in self.variables)

    def present(self) -> bool:
        return all(self.values())

    def query(self) -> str:
        """The credential as the query parameter the portal reads it from, `&` first."""

        if not self.param:
            return ""
        return "&" + urllib.parse.urlencode({self.param: self.values()[0]})

    def headers(self) -> dict[str, str]:
        if self.param:
            return {}
        pair = base64.b64encode(":".join(self.values()).encode()).decode()
        return {"Authorization": f"Basic {pair}"}


class Source:
    """One national product: the manifest facts, and a way to obtain rasters for a box.

    `vertical_datum` is the datum the product's heights are on, and it has to name a
    height system `ORTHOMETRIC` recognises. The archive is orthometric metres, and an
    ellipsoidal height differs from one by tens of metres, which is the size of a lift.

    `resolution_m` is the product's step, and it is `None` for a product that has no one
    step: the step of an ELVIS order is whatever survey the order covered.

    The credit and the box that the product covers are in its row `dtm-<key>` of
    data/sources.toml: `attribution` and `extent`.

    Four keywords are for a source behind an account. `credential` is what the portal
    wants before it answers and `credential_hosts` are the hosts it may be sent to;
    `grid_epsg` is the grid its ESRI ASCII files are on, because that format carries no
    CRS; and `confirm_datum` is the datum a delivery has to be confirmed as, for a portal
    that also publishes an ellipsoidal one.

    `void` is a height inside the plausible range that the service answers for land it does
    not hold and does not declare as nodata, such as GUGiK's 0 abroad.

    `blend_m` is how far a service that resamples blends an undeclared void into the heights beside
    it: each height that near a value outside the plausible range is void too.

    `summit` is `(name, lon, lat, metres)`, a surveyed summit, the highest point within a kilometre,
    that the model must read before a prepare uses it: an ellipsoidal or wrongly referenced model
    misses it by tens of metres. A row with a summit may give `None` as its datum, which then says
    where it was checked; a row without one must name a system of `ORTHOMETRIC`.

    `shared` is the directory that the tiles of one prepare share; the fetch command sets it.
    """

    shared = None

    #: How this kind of adapter carries a credential: `"query"` when its requests are
    #: URLs it builds itself, `"headers"` when it downloads published files, and `None`
    #: when it carries none at all. A row whose credential does not match its adapter is
    #: refused where it is written, because a credential the fetch path drops on the floor
    #: is a request that goes out unsigned and comes back as an error page.
    credential_style = None

    def __init__(self, key, country, product, resolution_m, licence, vertical_datum,
                 credential=None, credential_hosts=(), grid_epsg=None, confirm_datum=None,
                 void=None, blend_m=None, summit=None):
        if vertical_datum is None and summit is not None:
            name, _, _, metres = summit
            vertical_datum = f"orthometric, checked at {name} ({metres} m)"
        self.check_datum(key, vertical_datum, summit)
        self.check_credential(key, credential, credential_hosts)
        self.key = key
        self.country = country
        self.product = product
        self.resolution_m = resolution_m
        self.licence = licence
        self.vertical_datum = vertical_datum
        self.credential = credential
        self.credential_hosts = credential_hosts
        self.grid_epsg = grid_epsg
        self.confirm_datum = confirm_datum
        self.void = void
        self.blend_m = blend_m
        self.summit = summit
        # The files of the last fetch that the catalogue names and the server does not hold, and
        # the boxes that a server cannot read while it reads others.
        self.missing = []

    @property
    def attribution(self) -> str:
        """The credit; a `{month}` or `{year}` in it stays for `credit` to fill."""

        return registry(self.key)["attribution"]

    @property
    def extent(self) -> tuple[float, float, float, float]:
        """The box the product covers: west, south, east, north in degrees."""

        return tuple(registry(self.key)["extent"])

    def grid_crs(self):
        """The CRS of a grid that carries none, from the row, or `None`."""

        return CRS.from_epsg(self.grid_epsg) if self.grid_epsg else None

    def check_credential(self, key: str, credential, hosts) -> None:
        """Whether this adapter can honour the credential the row states.

        The check is at the row, not at the request, because a credential the fetch path
        never reads is not a smaller problem than a wrong one: the request goes out
        unsigned and the portal answers with an error page.
        """

        if credential is None:
            if hosts:
                raise Refuse(f"{key}: credential_hosts without a credential says nothing")
            return
        wanted = "query" if credential.param else "headers"
        if wanted != self.credential_style:
            raise Refuse(f"{key}: a credential in the {wanted} cannot be carried by "
                         f"{type(self).__name__}, whose requests carry "
                         f"{self.credential_style or 'no credential'}")
        if wanted == "headers" and not hosts:
            raise Refuse(f"{key}: a credential sent as a header needs credential_hosts, the "
                         "hosts it may be sent to, because an index names where a download is")

    @staticmethod
    def check_datum(key: str, datum: str, summit=None) -> None:
        if not datum:
            raise Refuse(f"{key}: a source without a vertical_datum cannot be registered")
        if any(word in datum.lower() for word in ELLIPSOIDAL):
            raise Refuse(
                f"{key}: `{datum}` is an ellipsoidal height, and the archive is orthometric "
                "metres; convert the product before it reaches the tail"
            )
        if summit is None and not any(name in datum for name in ORTHOMETRIC):
            raise Refuse(
                f"{key}: `{datum}` names no orthometric height system this tool recognises; "
                "add it to ORTHOMETRIC in sources/base.py if the agency documents one, or give "
                "the row a summit to check"
            )

    def require_credential(self) -> None:
        """Refuse a fetch the portal will not answer, before any request is made."""

        if self.credential is None or self.credential.present():
            return
        raise Refuse(f"{self.key} needs {self.credential.names} in the environment to fetch")

    def headers_for(self, url: str) -> dict[str, str]:
        """What a download of that URL carries, which is the credential or nothing.

        A STAC index names the host a download comes from, and an index is data, not
        code: a `href` that points somewhere else must not be handed the password. So the
        row states the hosts its credential belongs to and a URL outside them is refused
        by name — not fetched unsigned, because a download that quietly drops its
        credential comes back as an error page and not as a raster.
        """

        if self.credential is None or not self.credential.headers():
            return {}
        if urllib.parse.urlsplit(url).scheme != "https":
            raise Refuse(f"{self.key}: the index named `{url}`, which is not https, and HTTP "
                         "Basic is the password in clear text; it is not sent there")
        if not any(inside(url, suffix) for suffix in self.credential_hosts):
            raise Refuse(f"{self.key}: the index named `{host_of(url) or url}`, which is not "
                         f"one of this source's hosts ({', '.join(self.credential_hosts)}), "
                         "so the credential is not sent there")
        return self.credential.headers()

    def credit(self, fetched: str) -> str:
        """The attribution a published map must carry, for a source fetched on that day."""

        return self.fill(self.attribution, fetched)

    def fill(self, attribution: str, fetched: str) -> str:
        """`attribution` for a source fetched on that day: a `{year}` is the year of `fetched`.

        Most agencies ask for a fixed sentence. One asks for the month of the delivery in
        it, which a row overrides this to fill.
        """

        return attribution.replace("{year}", fetched[:4])

    def fetch(self, bbox, workdir) -> list[Path]:
        raise Refuse(f"{self.key} has no adapter")


class ManualSource(Source):
    """A registered product with no unattended fetch, and `why` in the refusal.

    A source is here when a download needs a credential, when it is a whole-country
    archive, or when its index is a shape the tool does not read yet. The row stays in the
    registry either way, so the licence, the attribution and the datum are recorded and
    the delivery that `OBC_REFERENCE_<KEY>_INPUT` names is read like fetched rasters.
    """

    def __init__(self, *args, why, **kw):
        super().__init__(*args, **kw)
        self.why = why

    def fetch(self, bbox, workdir) -> list[Path]:
        raise Refuse(f"{self.key}: {self.why}. Order the rasters by hand and set "
                     f"OBC_REFERENCE_{self.key.upper().replace('-', '_')}_INPUT to the delivery")
