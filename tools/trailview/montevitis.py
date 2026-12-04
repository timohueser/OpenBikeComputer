"""The vineyard footprints in the MONTEVITIS parcel and centroid distribution."""

import subprocess

import numpy as np
import pyogrio
import shapely


def vineyard_mask(archive, work, bounds):
    # The publisher uses PPMd ZIP members, which Python's zipfile cannot inflate.
    subprocess.run(["7z", "e", f"-o{work}", "--", str(archive), "vector_files/Vineyards.gpkg"],
                   check=True, stdout=subprocess.DEVNULL)
    _, _, wkb, _ = pyogrio.raw.read(work / "Vineyards.gpkg", layer="Vineyards", columns=[], bbox=tuple(bounds))
    if not len(wkb):
        return None
    parcels = shapely.make_valid(shapely.from_wkb(wkb), method="structure", keep_collapsed=False)
    polygons = shapely.get_parts(shapely.union_all(parcels))
    mask = work / "mask.gpkg"
    pyogrio.raw.write(mask, geometry=shapely.to_wkb(polygons), fields=["cover"],
                      field_data=[np.full(len(polygons), "vineyard", object)], geometry_type="Polygon",
                      crs="EPSG:4326", driver="GPKG", layer="Vineyards")
    return mask
