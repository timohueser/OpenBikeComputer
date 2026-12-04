"""Current terrain at a BGT survey instant from the PDOK OGC API Features collections."""

import json
from urllib.parse import parse_qs, urlencode, urlsplit

from .sources import get, write


def fetch_bgt(endpoint, entry, bounds, out):
    field, instant = entry["field"], entry["datetime"]
    classes = {native for native, _ in entry["legend"]["classes"]}
    literals = ", ".join("'" + value.replace("'", "''") + "'" for value in sorted(classes))
    crs = "http://www.opengis.net/def/crs/OGC/1.3/CRS84"
    query = {"bbox": ",".join(map(str, bounds)), "bbox-crs": crs, "crs": crs, "datetime": instant,
             "filter": f"{field} IN ({literals})", "limit": 1000, "f": "json"}
    url = endpoint + "?" + urlencode(query)
    for old in out.glob("features-*.geojson"):
        old.unlink()
    seen, visited = set(), set()
    pages = received = 0
    matched = None
    while url:
        if url in visited or url.split("?")[0] != endpoint or parse_qs(urlsplit(url).query).get("datetime") != [instant]:
            raise ValueError(f"Unexpected BGT page: {url}")
        visited.add(url)
        page = json.loads(get(url, check=json.loads))
        features = page["features"]
        if page["numberReturned"] != len(features):
            raise ValueError("Incomplete BGT page")
        received += len(features)
        if isinstance(page.get("numberMatched"), int):
            matched = page["numberMatched"]
        kept = []
        for feature in features:
            p = feature["properties"]
            key, cover = p["lokaal_id"], p[field]
            if (key in seen or cover not in classes or p["status"] != "bestaand" or p["plus_status"] in ("plan", "historie")
                    or p["tijdstip_registratie"] > instant
                    or any(p[end] and p[end] <= instant for end in ("eind_registratie", "termination_date"))):
                continue
            geometry = feature["geometry"]
            if geometry["type"] not in ("Polygon", "MultiPolygon"):
                raise ValueError(f"Unexpected BGT geometry for {key}")
            seen.add(key)
            kept.append({"type": "Feature", "id": key, "geometry": geometry, "properties": {field: cover}})
        if kept:
            write(out / f"features-{pages:05}.geojson", json.dumps({"type": "FeatureCollection", "features": kept}).encode())
        pages += 1
        url = next((link["href"] for link in page["links"] if link["rel"] == "next"), None)
    if matched is not None and received != matched:
        raise ValueError(f"BGT returned {received} of {matched} matched features")
