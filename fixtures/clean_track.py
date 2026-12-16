#!/usr/bin/env python3
"""Clean a recorded GPX ride of what the rider did not ride on the way: stops and excursions.

- A fix that repeats the second of the one before it is dropped, so the times rise strictly.
- A stop is a run of fixes that stays within a few metres and turns back on itself while the
  receiver wanders. Its middle fix stays, at its own time.
- An excursion is a stretch that turns back and returns to where it left, heading the same way:
  an out-and-back. It is cut where its way out comes closest to its way back, so a side road that
  runs beside the road is cut where it turns off. One straight step at the pace before it bridges
  it, and the fixes after it move earlier by the time saved. A hairpin is neither, because its legs
  head opposite ways.

Kept fixes keep their text, so the diff shows only what changed. A second run changes nothing.

    python3 fixtures/clean_track.py IN.gpx [OUT.gpx]    # OUT defaults to IN
"""

from __future__ import annotations

import datetime as dt
import math
import re
import sys
from pathlib import Path

POINT = re.compile(r'<trkpt lat="([-\d.]+)" lon="([-\d.]+)">.*?<time>([^<]+)</time>.*?</trkpt>')

# A stop stays within this distance of its first fix.
STOP_M = 6.0
# An excursion returns within this distance of where it left ...
BRIDGE_M = 25.0
# ... heading within this angle of the way it arrived, ...
HEADING_DEG = 60.0
# ... within this time.
WINDOW_S = 300.0
# Turning back on itself: one step turns at least this far from the step before.
REVERSAL_DEG = 120.0
# A step shorter than this has no bearing worth reading.
STEP_M = 0.5
# A heading is read over at least this much track, which steadies it against receiver noise.
HEADING_SPAN_M = 8.0


def distance_m(a, b) -> float:
    lat1, lon1, lat2, lon2 = map(math.radians, (a[0], a[1], b[0], b[1]))
    h = math.sin((lat2 - lat1) / 2) ** 2 + math.cos(lat1) * math.cos(lat2) * math.sin((lon2 - lon1) / 2) ** 2
    return 2 * 6_371_000.0 * math.asin(math.sqrt(h))


def bearing_deg(a, b) -> float:
    lat1, lon1, lat2, lon2 = map(math.radians, (a[0], a[1], b[0], b[1]))
    y = math.sin(lon2 - lon1) * math.cos(lat2)
    x = math.cos(lat1) * math.sin(lat2) - math.sin(lat1) * math.cos(lat2) * math.cos(lon2 - lon1)
    return math.degrees(math.atan2(y, x)) % 360


def turn_deg(a: float, b: float) -> float:
    return abs((b - a + 180) % 360 - 180)


class Reversal:
    """Watches the steps of a track for one that turns back on the step before."""

    def __init__(self):
        self.step, self.seen = None, False

    def add(self, a, b) -> bool:
        if distance_m(a, b) >= STEP_M:
            bearing = bearing_deg(a, b)
            self.seen |= self.step is not None and turn_deg(self.step, bearing) >= REVERSAL_DEG
            self.step = bearing
        return self.seen


def heading(points, k: int, step: int) -> float | None:
    """The bearing of the track arriving at `k` (step -1) or leaving it (step +1)."""
    other = k + step
    while 0 <= other < len(points) and distance_m(points[k], points[other]) < HEADING_SPAN_M:
        other += step
    if not 0 <= other < len(points):
        return None
    return bearing_deg(points[other], points[k]) if step < 0 else bearing_deg(points[k], points[other])


def stop_end(points, a: int) -> int | None:
    """The last fix of the stop that begins at `a`."""
    reversal, b = Reversal(), a
    while b + 1 < len(points) and distance_m(points[a], points[b + 1]) <= STOP_M:
        reversal.add(points[b], points[b + 1])
        b += 1
    return b if reversal.seen and b - a >= 2 else None


def returns(points, i: int) -> list[int]:
    """The fixes at which an excursion that leaves `i` returns."""
    arriving = heading(points, i, -1)
    if arriving is None:
        return []
    reversal, found = Reversal(), []
    for j in range(i + 1, len(points)):
        if points[j][2] - points[i][2] > WINDOW_S:
            break
        if not reversal.add(points[j - 1], points[j]) or distance_m(points[i], points[j]) > BRIDGE_M:
            continue
        leaving = heading(points, j, 1)
        if leaving is not None and turn_deg(arriving, leaving) <= HEADING_DEG:
            found.append(j)
    return found


def excursion(points, i: int) -> tuple[int, int] | None:
    """The fix an excursion that starts at `i` leaves from, and the farthest fix it returns at.

    It leaves from the fix in its leaving run that comes closest to a return: the run is `i` and the
    fixes after it that start an excursion too, up to the last return of `i`.
    """
    ends = returns(points, i)
    if not ends:
        return None
    best, k = (min(distance_m(points[i], points[j]) for j in ends), i, ends[-1]), i + 1
    while k < ends[-1] and (back := returns(points, k)):
        best = min(best, (min(distance_m(points[k], points[j]) for j in back), k, back[-1]))
        k += 1
    return best[1], best[2]


def without_stops(points, ids: list[int]) -> list[int]:
    track, kept, a = [points[k] for k in ids], [], 0
    while a < len(ids):
        b = stop_end(track, a)
        if b is None:
            kept.append(ids[a])
            a += 1
        else:
            run = ids[a : b + 1]
            kept.append(min(run, key=lambda k: sum(distance_m(points[k], points[m]) for m in run)))
            a = b + 1
    return kept


def clean(points: list[tuple[float, float, float]]) -> tuple[list[int], list[float], list[str]]:
    """The fixes to keep, the seconds each moves earlier, and a line for each excursion."""
    ids = [k for k in range(len(points)) if k == 0 or points[k][2] != points[k - 1][2]]
    ids = without_stops(points, ids)
    pts = [points[k] for k in ids]
    keep, shift, notes, saved, i, km = [0], [0.0], [], 0.0, 0, 0.0
    while i < len(pts) - 1:
        found = excursion(pts, i)
        if found is None or found[0] > i:
            km += distance_m(pts[i], pts[i + 1]) / 1000
            i += 1
        else:
            j = found[1]
            bridge = distance_m(pts[i], pts[j])
            path = sum(distance_m(pts[k], pts[k + 1]) for k in range(i, j))
            saved += pts[j][2] - pts[i][2] - max(1.0, round(bridge / speed_before(pts, i)))
            notes.append(f"km {km:.2f}: an excursion of {path:.0f} m, bridged by {bridge:.0f} m")
            km += bridge / 1000
            i = j
        keep.append(i)
        shift.append(saved)
    return [ids[k] for k in keep], shift, notes


def speed_before(points, i: int) -> float:
    """The mean speed over the minute before `i`, at least a walking pace."""
    k = i
    while k > 0 and points[i][2] - points[k - 1][2] <= 60:
        k -= 1
    path = sum(distance_m(points[m], points[m + 1]) for m in range(k, i))
    return max(1.0, path / max(1.0, points[i][2] - points[k][2]))


def parse_time(text: str) -> float:
    return dt.datetime.fromisoformat(text.replace("Z", "+00:00")).timestamp()


def format_time(seconds: float) -> str:
    return dt.datetime.fromtimestamp(seconds, dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def main(argv: list[str]) -> int:
    if len(argv) not in (2, 3):
        print(__doc__.strip().splitlines()[-1].strip(), file=sys.stderr)
        return 2
    source, target = Path(argv[1]), Path(argv[-1])
    lines = source.read_text().splitlines(keepends=True)
    rows = [(n, POINT.search(line)) for n, line in enumerate(lines)]
    rows = [(n, m) for n, m in rows if m]
    points = [(float(m.group(1)), float(m.group(2)), parse_time(m.group(3))) for _, m in rows]
    keep, shift, notes = clean(points)
    moved = {rows[k][0]: s for k, s in zip(keep, shift)}
    out = []
    for n, line in enumerate(lines):
        match = POINT.search(line)
        if not match:
            out.append(line)
        elif n in moved:
            out.append(line.replace(match.group(3), format_time(parse_time(match.group(3)) - moved[n])))
    target.write_text("".join(out))
    for note in notes:
        print(f"  {note}")
    print(f"{source}: kept {len(keep)} of {len(points)} fixes, {shift[-1]:.0f} s saved")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
