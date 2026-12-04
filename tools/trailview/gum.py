"""The indexed surface-sediment Shapefile in the GUM distribution."""

import shutil
import tempfile
import zipfile
from pathlib import Path

from .sources import RESERVE, write


def unpack(archive, work):
    name = "GUM_v1.0"
    target = work / name
    if not target.is_dir():
        work.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=work) as tmp, zipfile.ZipFile(archive) as outer:
            inner = Path(tmp) / f"{name}.zip"
            if shutil.disk_usage(work).free < outer.getinfo(inner.name).file_size + RESERVE:
                raise RuntimeError(f"{work}: insufficient space for the GUM survey archive")
            with outer.open(inner.name) as src, inner.open("wb") as dst:
                shutil.copyfileobj(src, dst, 1 << 20)
            with zipfile.ZipFile(inner) as survey:
                members = [survey.getinfo(f"{name}/{name}.{ext}") for ext in
                           ("shp", "shx", "dbf", "prj", "cpg")]
                members.extend(m for m in survey.infolist() if m.filename in
                               (f"{name}/{name}.sbn", f"{name}/{name}.sbx"))
                if shutil.disk_usage(work).free < sum(m.file_size for m in members) + RESERVE:
                    raise RuntimeError(f"{work}: insufficient space for the GUM Shapefile")
                for m in members:
                    survey.extract(m, tmp)
            (Path(tmp) / name).rename(target)
    if not (work / ".complete").exists():
        write(work / ".complete", b"")
    return target / f"{name}.shp"
