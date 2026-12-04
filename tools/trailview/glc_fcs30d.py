"""Capture the 2022 GLC_FCS30D forest classes on their native grid inside Belarus."""

import json
import tempfile
from pathlib import Path

import rasterio
from rasterio.mask import mask
from rasterio.shutil import copyfiles
from shapely.geometry import Polygon, box

from . import sources


def capture(url, bounds, out):
    countries = json.loads(sources.GROUND.with_name("countries.json").read_bytes())["countries"]
    country, = [place for place in countries if place["iso"] == "by"]
    ring, = country["rings"]
    window = Polygon(ring).intersection(box(*bounds))
    for west in (20, 25, 30):
        strip = "E30-E35" if west == 30 else "E20-E25"
        archive = f"GLC_FCS30D_19852022maps_{strip}"
        for north in (55, 60):
            area = window.intersection(box(west, north - 5, west + 5, north))
            target = out / f"E{west}N{north}.tif"
            if area.area == 0 or target.exists():
                continue
            member = f"GLC_FCS30D_20002022_E{west}N{north}_Annual_V1.1.tif"
            remote = f"/vsizip/{{/vsicurl/{url}/{archive}.zip}}/{archive}/{member}"
            # Stream one deflated member once. Random TIFF reads inside it would repeat its inflation.
            with tempfile.TemporaryDirectory(dir=out) as tmp, rasterio.Env(GDAL_DISABLE_READDIR_ON_OPEN="EMPTY_DIR"):
                local = Path(tmp) / member
                copyfiles(remote, local)
                with rasterio.open(local) as src:
                    if src.count != 23 or src.crs != "EPSG:4326":
                        raise ValueError(f"{member}: expected annual 2000–2022 bands in WGS84")
                    pixels, transform = mask(src, [area], indexes=23, crop=True, nodata=0)
                    part = Path(tmp) / target.name
                    with rasterio.open(part, "w", driver="GTiff", count=1, crs=src.crs, transform=transform,
                                       height=pixels.shape[0], width=pixels.shape[1], dtype=pixels.dtype,
                                       nodata=0, compress="deflate", tiled=True) as dst:
                        dst.write(pixels, 1)
                    part.replace(target)
