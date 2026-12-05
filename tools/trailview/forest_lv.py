"""State Forest Register subcompartments, distributed as regional solid 7z archives."""

from pathlib import Path
import subprocess
import tempfile

import numpy as np


SPECIES = [f"s1{i}" for i in range(5)]
SHARES = [f"k1{i}" for i in range(5)]
NEEDLELEAF = "1 3 13 14 15 22 23 28 29".split()
BROADLEAF = "4 6 8 9 10 11 12 16 17 18 19 20 21 24 25 26 27 32 35 50 61 62 63 64 65 66 67 68".split()


def categories(land, species, shares):
    weights = np.nan_to_num(np.asarray(shares))
    needle = np.sum(weights * np.isin(species, NEEDLELEAF), axis=0)
    broad = np.sum(weights * np.isin(species, BROADLEAF), axis=0)
    # A complete first storey totals ten. An unrecognised share cannot establish a mixed stand.
    forest = np.select([needle >= 8, broad >= 8, (needle >= 3) & (broad >= 3)],
                       ["needleleaf", "broadleaf", "mixed"], default="")
    return np.where((land == "10") & (weights.sum(axis=0) == 10), forest, land)


def districts(archive, bounds, scratch):
    import pyogrio
    from pyproj import Transformer

    with tempfile.TemporaryDirectory(dir=scratch) as work:
        def extract(*patterns):
            subprocess.run(["7z", "e", "-t7z", "-y", "-r", f"-o{work}", "--", str(archive), *patterns],
                           check=True, stdout=subprocess.DEVNULL)

        # District geometry is small. A single district's fixed-width DBF can exceed a gigabyte.
        extract("nodala*.shp", "nodala*.shx", "nodala*.prj", "nodala*.cpg")
        shapes = sorted(Path(work).glob("nodala*.shp"))
        if not shapes:
            raise ValueError(f"{archive}: no forest register districts")
        for shape in shapes:
            info = pyogrio.read_info(shape)
            w, s, e, n = Transformer.from_crs("EPSG:4326", info["crs"], always_xy=True).transform_bounds(*bounds)
            x0, y0, x1, y1 = info["total_bounds"]
            if x0 < e and x1 > w and y0 < n and y1 > s:
                table = shape.with_suffix(".dbf")
                extract(table.name)
                if not table.is_file():
                    raise ValueError(f"{archive}: missing {table.name}")
                yield shape.name, shape
                table.unlink()
