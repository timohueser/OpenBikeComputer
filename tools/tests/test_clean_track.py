import contextlib
import importlib.util
import io
import math
import tempfile
import unittest
from pathlib import Path

MODULE_PATH = Path(__file__).resolve().parents[2] / "fixtures" / "clean_track.py"
SPEC = importlib.util.spec_from_file_location("clean_track", MODULE_PATH)
clean_track = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(clean_track)

LAT = 46.6
M_PER_DEG_LAT = 111_195.0


def track(xy_metres: list[tuple[float, float]], pace: float = 3.0) -> list[tuple[float, float, float]]:
    """Fixes at the given east and north metres, one second apart at most, timed at `pace`."""
    m_per_deg_lon = M_PER_DEG_LAT * math.cos(math.radians(LAT))
    points, t = [], 0.0
    for n, (x, y) in enumerate(xy_metres):
        if n:
            px, py = xy_metres[n - 1]
            t += max(1.0, round(math.hypot(x - px, y - py) / pace))
        points.append((LAT + y / M_PER_DEG_LAT, 8.3 + x / m_per_deg_lon, t))
    return points


def straight(x0: float, x1: float, y: float = 0.0, step: float = 6.0) -> list[tuple[float, float]]:
    n = round(abs(x1 - x0) / step)
    return [(x0 + (x1 - x0) * k / n, y) for k in range(n + 1)]


def out_and_back(gap: float = 3.0, steps: int = 15) -> list[tuple[float, float]]:
    """East 120 m, `steps` of 6 m up a side road and back down `gap` metres east of it, then on east."""
    up = [(120, 6 * k) for k in range(1, steps + 1)]
    down = [(120 + gap, 6 * k) for k in range(steps - 1, 0, -1)]
    return straight(0, 120) + up + down + straight(123 + gap, 240 + gap)


class CleanTrackTests(unittest.TestCase):
    def test_an_out_and_back_is_bridged_and_the_fixes_after_it_move_earlier(self):
        points = track(out_and_back())
        keep, shift, notes = clean_track.clean(points)
        kept = [points[k] for k in keep]
        self.assertEqual(len(notes), 1)
        self.assertLess(max((p[0] - LAT) * M_PER_DEG_LAT for p in kept), 1)
        self.assertGreater(shift[-1], 50)
        times = [p[2] - s for p, s in zip(kept, shift)]
        self.assertEqual(times, sorted(set(times)))

    def test_a_side_road_beside_the_road_is_cut_where_it_turns_off(self):
        # At the end of the road the trip turns back west 15 m beside it, and returns 3 m from that.
        side = [(114, -9)] + straight(108, 60, -15) + straight(60, 108, -12) + [(114, -6)]
        points = track(straight(0, 120) + side + straight(120, 240))
        keep, _, notes = clean_track.clean(points)
        self.assertEqual(len(notes), 1)
        self.assertGreater(min((points[k][0] - LAT) * M_PER_DEG_LAT for k in keep), -1)

    def test_a_return_far_from_where_it_left_stays_whole(self):
        points = track(out_and_back(gap=40))
        keep, shift, notes = clean_track.clean(points)
        self.assertEqual(keep, list(range(len(points))))
        self.assertEqual((notes, shift[-1]), ([], 0.0))

    def test_a_side_trip_longer_than_the_window_stays_whole(self):
        # The legs stand 10 m apart, so no turn at the top reads as a stop.
        self.assertTrue(clean_track.clean(track(out_and_back(gap=10)))[2])
        points = track(out_and_back(gap=10, steps=100))
        self.assertGreater(points[-1][2], clean_track.WINDOW_S)
        keep, shift, notes = clean_track.clean(points)
        self.assertEqual(keep, list(range(len(points))))
        self.assertEqual((notes, shift[-1]), ([], 0.0))

    def test_a_hairpin_stays_whole(self):
        # Up one leg and down another 20 m beside it. One step rounds the bend, as a receiver that
        # logs sparsely draws it, so the track turns back in a single step.
        points = track([(0, 6 * k) for k in range(21)] + [(20, 104 - 6 * k) for k in range(18)])
        keep, shift, notes = clean_track.clean(points)
        self.assertEqual(keep, list(range(len(points))))
        self.assertEqual((notes, shift[-1]), ([], 0.0))

    def test_a_stop_keeps_its_middle_fix_at_its_own_time(self):
        wander = [(60, 0), (64, 1), (65, -1), (64, 0), (65, 1), (64, -1)]
        first = len(straight(0, 60)) - 1
        points = track(straight(0, 60) + wander[1:] + straight(70, 130))
        keep, shift, notes = clean_track.clean(points)
        stop = range(first, first + len(wander))
        self.assertEqual([k for k in keep if k in stop], [first + 3])
        self.assertEqual((notes, shift[-1]), ([], 0.0))

    def test_a_repeated_second_is_dropped(self):
        points = track(straight(0, 60))
        points.insert(3, (points[3][0] + 1e-6, points[3][1], points[2][2]))
        keep, _, _ = clean_track.clean(points)
        self.assertNotIn(3, keep)
        self.assertEqual(len(keep), len(points) - 1)

    def test_a_second_run_changes_nothing(self):
        lines = ['<?xml version="1.0" encoding="UTF-8"?>\n<gpx><trk><trkseg>\n']
        for lat, lon, t in track(out_and_back()):
            lines.append(f'<trkpt lat="{lat:.6f}" lon="{lon:.6f}"><ele>1000.0</ele>'
                         f'<time>{clean_track.format_time(t)}</time></trkpt>\n')
        lines.append("</trkseg></trk></gpx>\n")
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "ride.gpx"
            path.write_text("".join(lines))
            with contextlib.redirect_stdout(io.StringIO()):
                clean_track.main(["clean_track.py", str(path)])
                once = path.read_text()
                clean_track.main(["clean_track.py", str(path)])
            self.assertNotEqual(once, "".join(lines))
            self.assertEqual(path.read_text(), once)


if __name__ == "__main__":
    unittest.main()
