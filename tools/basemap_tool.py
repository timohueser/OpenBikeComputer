"""Prepare the Protomaps and Planetiler executable from a pinned source archive."""

import argparse
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile
import xml.etree.ElementTree as ET

# The planner draws the lifts that riders take (`obc_places::kind::rider_lift`); the upstream rule keeps
# only cable cars. Upstream draws a private lift from zoom 15 only.
LIFTS = ("""      with("aerialway", "cable_car"),
      use("kind", "aerialway"),
      use("kindDetail", "cable_car"),""", """      with("aerialway", "cable_car", "gondola", "mixed_lift", "chair_lift"),
      use("kind", "aerialway"),
      use("kindDetail", fromTag("aerialway")),""")


def patch(source):
    """Apply the planner's changes to the upstream rules; an upstream change that moves a rule fails here."""
    roads = source / "tiles/src/main/java/com/protomaps/basemap/layers/Roads.java"
    text = roads.read_text()
    old, new = LIFTS
    if text.count(old) != 1:
        raise ValueError(f"{roads.name} no longer has the cable car rule that the planner widens")
    roads.write_text(text.replace(old, new))


def prepare(archive, output):
    """Only tool preparation runs Maven, which can download packages."""
    with tempfile.TemporaryDirectory(dir=output.parent) as temporary:
        root = Path(temporary)
        with tarfile.open(archive) as bundle:
            bundle.extractall(root, filter="data")
        source, = root.iterdir()
        tiles = source / "tiles"
        pom = ET.parse(tiles / "pom.xml")
        planetiler = pom.findtext("{*}properties/{*}planetiler.version")
        if not planetiler or "SNAPSHOT" in planetiler or not re.fullmatch(r"\d+\.\d+\.\d+(?:[.-][A-Za-z0-9]+)*", planetiler):
            raise ValueError("The basemap tool must pin a Planetiler release")
        patch(source)
        # The assembly plugin cannot load Maven's HTTP transport on Debian's Maven, so a download
        # during `package` fails; every download happens before it.
        subprocess.run(["mvn", "-B", "-q", "dependency:go-offline"], cwd=tiles, check=True)
        subprocess.run(["mvn", "-B", "-q", "-o", "package", "-DskipTests",
                        "-Dproject.build.outputTimestamp=2024-01-01T00:00:00Z"],
                       cwd=tiles, check=True)
        shutil.copyfile(tiles / "target/protomaps-basemap-HEAD-with-deps.jar", output)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    prepare(args.archive, args.output)


if __name__ == "__main__":
    main()
