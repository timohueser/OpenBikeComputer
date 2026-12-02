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


def ispra_units(archive, legend):
    """Join mapped polygons to their INSPIRE units. ISPRA lists rock terms without dominance, so
    only a set of named constituents that agree on one known lithology can replace the coarser map."""
    from xml.etree import ElementTree

    href = "{http://www.w3.org/1999/xlink}href"
    gml = "{http://www.opengis.net/gml/3.2}"
    ge = "{http://inspire.ec.europa.eu/schemas/ge-core/4.0}"
    codes = {}
    with zipfile.ZipFile(archive) as package:
        member, = [name for name in package.namelist() if name.endswith(".gml")]
        with package.open(member) as src:
            for _, feature in ElementTree.iterparse(src, events=("end",)):
                if feature.tag != gml + "featureMember":
                    continue
                unit = feature.find(ge + "GeologicUnit")
                if unit is not None:
                    materials = unit.iterfind(f"{ge}composition/{ge}CompositionPart/{ge}material")
                    rocks = {legend(m.get(href)) for m in materials if m.get(href)}
                    if len(rocks) == 1 and 0 not in rocks:
                        codes["#" + unit.attrib[gml + "id"]] = rocks.pop()
                feature.clear()
    return f"/vsizip/{{{archive}}}/{member}", codes
