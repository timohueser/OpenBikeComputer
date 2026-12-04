"""Belarus mire polygons and the peat-type survey card linked by each polygon."""

import json
import re
from urllib.error import HTTPError

from shapely.geometry import box, shape

from .sources import get, write


def raised_bog(card):
    text = " ".join(re.sub(r"<[^>]*>", " ", card).split())

    def hectares(label):
        match = re.search(label + r",? ([0-9]+(?:[.,][0-9]+)?) га\b", text)
        return float(match[1].replace(",", ".")) if match else None

    total = hectares("Общая площадь")
    return (total is not None and total > 0 and hectares("Верховое болота") == total
            and hectares("Низинное болото") == hectares("Переходное болота") == 0
            and re.search(r"Степень нарушенности, 1 Естественное болото\b", text) is not None)


def fetch(url, bounds, out):
    window = box(*bounds)
    body = get(url).decode("utf-8-sig").strip()
    if not body.startswith("var json_1 ="):
        raise ValueError("unexpected peatlands.by mire layer")
    inventory = json.loads(body.partition("=")[2].rstrip(";"))
    features = []
    for feature in inventory["features"]:
        props = feature["properties"]
        if props["ОБЪЕКТ"] != "Болото" or not window.intersects(shape(feature["geometry"])):
            continue
        card = re.fullmatch(r"https?://(?:www\.)?peatlands\.by(/frontend/web/site/inner-add\?id=[0-9]+)", props["КАРТОЧКА"] or "")
        if card is None:
            continue
        try:
            page = get("https://www.peatlands.by" + card[1])
        except HTTPError as error:
            if error.code == 404:
                continue
            raise
        if raised_bog(page.decode()):
            features.append({**feature, "properties": {"mire": "raised"}})
    write(out / "features-00000.geojson", json.dumps({"type": "FeatureCollection", "features": features}).encode())
