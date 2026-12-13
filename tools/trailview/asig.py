"""ASIG polygon layers served by GeoServer WMS as attributed KML."""

import json
import time
import xml.etree.ElementTree as ET

import shapely
from shapely.geometry import MultiPolygon, Polygon, mapping

from . import sources

# Whole formations can have thousands of vertices. Bound each reply independently of the box area.
PAGE = 64
KML = "{http://www.opengis.net/kml/2.2}"


def folder(body, layer):
    try:
        root = ET.fromstring(body)
    except ET.ParseError as error:
        raise ValueError(f"{layer}: incomplete KML") from error
    found = root.find(f"{KML}Document/{KML}Folder")
    if (root.tag != KML + "kml" or found is None or found.findtext(KML + "name") != layer
            or any(root.find(f".//{KML}{tag}") is not None for tag in ("GroundOverlay", "NetworkLink"))):
        raise ValueError(f"{layer}: expected a KML polygon folder")
    return found


def ring(boundary):
    if boundary is None:
        raise ValueError("Missing ASIG polygon boundary")
    coordinates = boundary.findtext(f"{KML}LinearRing/{KML}coordinates", "").split()
    points = [tuple(map(float, coordinate.split(",")[:2])) for coordinate in coordinates]
    if len(points) < 4 or points[0] != points[-1]:
        raise ValueError("Incomplete ASIG polygon ring")
    return points


def features(page, entry, legend, bounds, after, tolerance):
    kept = []
    field = entry["field"]
    for mark in page.findall(KML + "Placemark"):
        attrs = {item.attrib["name"]: item.text for item in mark.iter(KML + "SimpleData")}
        fid = int(attrs["ogc_fid"])
        if fid <= after or mark.attrib["id"] != f"{entry['layer']}.{fid}":
            raise ValueError(f"{entry['layer']}: unexpected or repeated feature {fid} after {after}")
        after = fid
        value = mark.findtext(KML + "name") if field == "name" else attrs.get(field)
        if not legend(value):
            continue
        polygons = [Polygon(ring(p.find(KML + "outerBoundaryIs")), [ring(b) for b in p.findall(KML + "innerBoundaryIs")])
                    for p in mark.iter(KML + "Polygon")]
        if not polygons:
            raise ValueError(f"{entry['layer']}.{fid}: missing polygon")
        shape = MultiPolygon(polygons)
        if shape.intersects(bounds):
            shape = shapely.transform(shape.simplify(tolerance), lambda xy: xy.round(6))
            kept.append({"type": "Feature", "id": fid, "properties": {field: value}, "geometry": mapping(shape)})
    return after, kept


def fetch(source, entry, bounds, out, tolerance):
    extent = source["extent"]
    west, south = map(max, zip(extent[:2], bounds[:2]))
    east, north = map(min, zip(extent[2:], bounds[2:]))
    if west >= east or south >= north:
        return
    box = shapely.box(west, south, east, north)
    layer = entry["layer"]
    # The published polygon style has no scale limits. QTTB's thematic style hides parcels at small scales.
    params = dict(service="WMS", version="1.1.1", request="GetMap", layers=layer, styles="polygon",
                  srs="EPSG:4326", bbox=",".join(map(str, box.bounds)), width=384, height=384,
                  format="application/vnd.google-earth.kml+xml", format_options="kmscore:100;extendedData:true",
                  sortBy="ogc_fid", maxFeatures=PAGE)
    legend = sources.Legend(entry["legend"], {name: 1 for _, name in entry["legend"]["classes"]})
    cursor = out / ".cursor"
    index, after = json.loads(cursor.read_bytes()) if cursor.exists() else (0, -1)
    while True:
        params["cql_filter"] = f"ogc_fid > {after}"
        # ASIG's GeoServer answers 404 now and then for a page that it serves a minute later.
        body = sources.get(source["fetch"]["url"], params=params, check=lambda b: folder(b, layer), transient=(404,))
        last, kept = features(folder(body, layer), entry, legend, box, after, tolerance)
        target = out / f"features-{index:05}.geojson"
        if kept:
            sources.write(target, json.dumps({"type": "FeatureCollection", "features": kept}).encode())
            index += 1
        else:
            target.unlink(missing_ok=True)  # A retry can find that an uncheckpointed page has changed.
        if last == after:
            return
        after = last
        sources.write(cursor, json.dumps([index, after]).encode())
        time.sleep(0.25)
