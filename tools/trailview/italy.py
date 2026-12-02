"""Access to the regional and national survey packages of Italy."""

from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile


def tuscany_shape(archive, work, layer):
    """The indexed land-use Shapefile from the publisher's 7z inside a zip. The capture lock
    protects the shared copy; a stopped extraction leaves the next capture a fresh attempt."""
    target = work / "ucs2019"
    if not target.is_dir():
        work.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=work) as tmp, zipfile.ZipFile(archive) as outer:
            inner = Path(tmp) / "survey.7z"
            member, = [name for name in outer.namelist() if name.endswith(".7z")]
            with outer.open(member) as src, inner.open("wb") as dst:
                shutil.copyfileobj(src, dst, 1 << 20)
            extracted = Path(tmp) / "shape"
            prefix = f"USO_E_COPERTURA_DEL_SUOLO_REGIONE_TOSCANA/SHP/{layer}"
            suffixes = (".shp", ".shx", ".dbf", ".prj", ".qix")
            subprocess.run(["7z", "e", "-y", f"-o{extracted}", inner, *(prefix + s for s in suffixes)], check=True)
            if not all((extracted / (layer + s)).is_file() for s in suffixes):
                raise ValueError(f"{archive}: incomplete {layer} Shapefile")
            extracted.rename(target)
    return target / f"{layer}.shp"
