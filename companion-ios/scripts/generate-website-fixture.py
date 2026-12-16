#!/usr/bin/env python3
"""Build the companion website fixture from the simulator's canonical Grimsel GPX.

The imported plan is the route the device stores, and the finished ride is the same climb, which the
browser demo rides to the top. Change ROUTE_GPX and DISPLAY_NAME when the showcase route changes,
then run this script (the screenshot capture script also runs it). `--check` is CI's drift guard.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import math
from pathlib import Path
import sys
import xml.etree.ElementTree as ET


SCRIPT_DIR = Path(__file__).resolve().parent
REPO_DIR = SCRIPT_DIR.parent.parent
ROUTE_GPX = REPO_DIR / "fixtures/sources/sim-grimsel/tracks/grimsel-climb.gpx"
DISPLAY_NAME = "Grimsel Pass"
FIXTURE_DIR = REPO_DIR / "companion-ios/Packages/OBCKit/Sources/OBCMock/Fixtures"
FIXTURE_JSON = FIXTURE_DIR / "website.json"
IMPORT_GPX = REPO_DIR / "companion-ios/Packages/OBCKit/Sources/OBCFormats/Resources/grimsel-pass.gpx"
GPX_NS = "http://www.topografix.com/GPX/1/1"


def parse_time(value: str) -> dt.datetime:
    return dt.datetime.fromisoformat(value.replace("Z", "+00:00"))


def iso_time(value: dt.datetime) -> str:
    return value.astimezone(dt.timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")


def distance_m(a: dict[str, object], b: dict[str, object]) -> float:
    radius = 6_371_000.0
    lat1 = math.radians(float(a["lat"]))
    lat2 = math.radians(float(b["lat"]))
    dlat = lat2 - lat1
    dlon = math.radians(float(b["lon"]) - float(a["lon"]))
    h = math.sin(dlat / 2) ** 2 + math.cos(lat1) * math.cos(lat2) * math.sin(dlon / 2) ** 2
    return 2 * radius * math.asin(math.sqrt(h))


def sample(points: list[dict[str, object]], maximum: int = 96) -> list[dict[str, object]]:
    if len(points) <= maximum:
        return points
    indices = {round(i * (len(points) - 1) / (maximum - 1)) for i in range(maximum)}
    return [points[i] for i in sorted(indices)]


def load_gpx(path: Path) -> tuple[list[dict[str, object]], dt.datetime, dt.datetime]:
    root = ET.parse(path).getroot()
    points: list[dict[str, object]] = []
    times: list[dt.datetime] = []
    for node in root.findall(f".//{{{GPX_NS}}}trkpt"):
        elevation = node.findtext(f"{{{GPX_NS}}}ele")
        timestamp = node.findtext(f"{{{GPX_NS}}}time")
        if elevation is None or timestamp is None:
            continue
        parsed_time = parse_time(timestamp)
        points.append({
            "lat": round(float(node.attrib["lat"]), 6),
            "lon": round(float(node.attrib["lon"]), 6),
            "ele": round(float(elevation), 1),
        })
        times.append(parsed_time)
    if len(points) < 2:
        raise SystemExit(f"{path} contains fewer than two timestamped track points")
    return points, times[0], times[-1]


def stats(points: list[dict[str, object]], started: dt.datetime, ended: dt.datetime) -> tuple[int, int, int]:
    distance = round(sum(distance_m(a, b) for a, b in zip(points, points[1:])))
    climb = round(sum(max(0.0, float(b["ele"]) - float(a["ele"])) for a, b in zip(points, points[1:])))
    return distance, climb, round((ended - started).total_seconds())


def fixture(points: list[dict[str, object]], started: dt.datetime, ended: dt.datetime) -> dict[str, object]:
    distance, climb, moving = stats(points, started, ended)
    compact = sample(points)
    return {
        "deviceInfo": {
            "name": "Trailhead",
            "firmwareVersion": "0.4.2",
            "hardwareVersion": "nRF54LM20 rev B",
            "serial": "OBC-WEBSITE-01",
            "storeID": "1111111111111111111111110bc00001",
            "protocolVersion": 4,
        },
        "config": {"name": "Trailhead", "units": "metric"},
        "battery": 82,
        "routes": [{
            "id": "grimsel-pass",
            "deviceObjectID": 7,
            "name": DISPLAY_NAME,
            "distanceMeters": distance,
            "elevationGainMeters": climb,
            "estimatedDuration": moving,
            "source": "gpx",
            "payloadBytes": max(1, distance * 12),
            "track": compact,
            "waypoints": [
                {
                    "name": "Start",
                    "note": "Guttannen",
                    "distanceAlongMeters": 0,
                    "lat": compact[0]["lat"],
                    "lon": compact[0]["lon"],
                },
                {
                    "name": "Grimsel Pass",
                    "note": "Finish",
                    "distanceAlongMeters": distance,
                    "lat": compact[-1]["lat"],
                    "lon": compact[-1]["lon"],
                },
            ],
        }],
        "rides": [{
            "id": "ride-grimsel-pass",
            "name": DISPLAY_NAME,
            "date": iso_time(started),
            "distanceMeters": distance,
            "movingTime": moving,
            "averageSpeedMps": round(distance / moving, 4),
            "climbMeters": climb,
            "payloadBytes": max(1, distance * 20),
            "zoneLimits": {"maxHeartRate": 185, "ftpWatts": 250},
            "track": compact,
        }],
    }


def import_gpx(source: Path) -> bytes:
    text = source.read_text()
    root = ET.fromstring(text)
    names = root.findall(f".//{{{GPX_NS}}}name")
    if names:
        old_name = names[0].text or ""
        text = text.replace(f"<name>{old_name}</name>", f"<name>{DISPLAY_NAME}</name>")
    return text.encode()


def reconcile(path: Path, content: bytes, check: bool) -> bool:
    current = path.read_bytes() if path.exists() else None
    if current == content:
        return True
    if check:
        print(f"stale generated website fixture: {path.relative_to(REPO_DIR)}", file=sys.stderr)
        return False
    path.write_bytes(content)
    print(f"updated {path.relative_to(REPO_DIR)}")
    return True


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    fixture_bytes = (json.dumps(fixture(*load_gpx(ROUTE_GPX)), indent=2, ensure_ascii=False) + "\n").encode()
    ok = reconcile(FIXTURE_JSON, fixture_bytes, args.check)
    ok = reconcile(IMPORT_GPX, import_gpx(ROUTE_GPX), args.check) and ok
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
