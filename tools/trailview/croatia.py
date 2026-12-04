"""Land-cover and parcel-part polygons from the Croatian State Geodetic Administration."""

import json
import tempfile
from datetime import datetime
from pathlib import Path
from xml.etree import ElementTree

import pyogrio
from pyproj import Transformer

from . import sources


def topographic_cover(archive, work):
    """Stream the national GML into a spatial index once under the archive copy lock."""
    target = work / "cover.gpkg"
    if not target.is_file():
        work.mkdir(parents=True, exist_ok=True)
        source = f"/vsizip/{{{archive}}}/LandCoverUnit.gml"
        with tempfile.TemporaryDirectory(dir=work) as tmp:
            part = Path(tmp) / target.name
            with pyogrio.open_arrow(source, columns=["cover"], batch_size=4096, DOWNLOAD_SCHEMA="NO",
                                    GFS_TEMPLATE=str(Path(__file__).with_name("ttb.gfs"))) as (meta, stream):
                pyogrio.write_arrow(stream, part, layer="LandCoverUnit", geometry_type="Unknown", crs=meta["crs"])
            part.replace(target)
    (work / ".complete").touch()
    return target


def municipalities(box):
    """The ATOM feed repeats the national extent. The zoning service names the local packages."""
    url = "https://api.uredjenazemlja.hr/services/inspire/cp_wms/ows"
    params = {"service": "WFS", "version": "2.0.0", "request": "GetFeature", "typeNames": "cp_wms:CP.CadastralZoning",
              "bbox": ",".join(map(str, box)) + ",urn:ogc:def:crs:EPSG::3765", "propertyName": "ID,LABEL",
              "outputFormat": "application/json", "sortBy": "ID", "count": sources.FEATURE_BATCH}
    ids, codes = set(), set()
    while True:
        page = json.loads(sources.get(url, params={**params, "startIndex": len(ids)}))
        rows = [f["properties"] for f in page["features"]]
        before = len(ids)
        ids.update(row["ID"] for row in rows)
        codes.update(row["LABEL"].split("-", 1)[0] for row in rows)
        total = page["numberMatched"]
        if len(ids) != before + len(rows) or len(ids) > total or (not rows and len(ids) < total):
            raise ValueError("Incomplete cadastral zoning page")
        if len(ids) == total:
            return codes


def packages(feed_url, codes):
    feed = ElementTree.fromstring(sources.get(feed_url))
    if feed.tag != "{http://www.w3.org/2005/Atom}feed":
        raise ValueError("Expected the Croatian cadastral ATOM feed")
    result = {}
    for entry in feed.findall("{*}entry"):
        url = entry.find("{*}link[@rel='alternate']").attrib["href"]
        code = Path(url).stem.removeprefix("ko-")
        if code in codes:
            updated = datetime.fromisoformat(entry.findtext("{*}updated"))
            result[f"{updated:%Y-%m-%d}_ko-{code}_{updated:%H%M%S}.gpkg"] = url
    return result


def fetch_cadastre(feed_url, entry, bounds, out):
    box = Transformer.from_crs(4326, 3765, always_xy=True).transform_bounds(*bounds, densify_pts=21)
    codes = municipalities(box)
    selected = packages(feed_url, codes) if codes else {}
    for old in out.glob("*_ko-*.gpkg"):
        if old.name not in selected:
            old.unlink()
    field = entry["field"]
    uses = ",".join(str(int(code)) for code, _ in entry["legend"]["classes"])
    for name, url in sorted(selected.items()):
        if (out / name).is_file():
            continue
        with tempfile.TemporaryDirectory(dir=out, prefix=".ko-") as tmp:
            archive = Path(tmp) / "municipality.zip"
            archive.write_bytes(sources.get(url))
            source = f"/vsizip/{{{archive}}}/nacini_uporabe_zemljista.gml"
            with pyogrio.open_arrow(
                source, layer=entry["layer"], columns=[field], bbox=box, where=f"{field} IN ({uses})",
                GFS_TEMPLATE=str(Path(__file__).with_name("dkp.gfs")), DOWNLOAD_SCHEMA="NO",
            ) as (meta, stream):
                part = Path(tmp) / name
                pyogrio.write_arrow(stream, part, layer=entry["layer"], geometry_type="Unknown", crs=meta["crs"])
            part.replace(out / name)
    if selected and packages(feed_url, codes) != selected:
        raise ValueError("The cadastral packages changed during capture; retry with the new edition")
