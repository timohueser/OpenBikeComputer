"""Read the Šar Planina survey's zipped ASCII grid once for random tile access."""

import zipfile
from pathlib import Path

import rasterio


def unpack(archive, target):
    with zipfile.ZipFile(archive) as package:
        grid, = [name for name in package.namelist() if Path(name).name == "sharas2lc.txt"]
    # SharaS2LC.prj specifies WGS84 / UTM 34N but its case differs from the grid's.
    with rasterio.open(f"/vsizip/{{{archive}}}/{grid}") as src:
        with rasterio.open(target, "w", driver="GTiff", width=src.width, height=src.height, count=1,
                           dtype="uint8", nodata=0, crs="EPSG:32634", transform=src.transform,
                           compress="deflate", blockysize=128) as dst:
            for _, window in dst.block_windows(1):
                # GDAL's unsigned byte conversion clamps both -9999 and -32768 to zero.
                dst.write(src.read(1, window=window, out_dtype="uint8"), 1, window=window)
    return target
