"""The Croatian topographic survey's INSPIRE land-cover polygons."""

import tempfile
from pathlib import Path

import pyogrio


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
