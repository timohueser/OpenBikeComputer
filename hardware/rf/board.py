"""Reads what an antenna model needs from a KiCad board file: the outline with its openings,
the copper fills, and the pads, copper shapes and body outline of a part.

Coordinates are those of the device export in `hardware/enclosure`: millimetres, the origin at
the centre of the board outline, x as in KiCad, y up (KiCad's y points down), z towards the
front of the board. Needs no KiCad: the board file is text, and it stores the zone fills.
"""

import math
import re

_TOKEN = re.compile(r'\(|\)|"(?:[^"\\]|\\.)*"|[^\s()]+')


def _parse(text):
    stack, node = [], []
    for token in _TOKEN.findall(text):
        if token == "(":
            stack.append(node)
            node = []
        elif token == ")":
            done, node = node, stack.pop()
            node.append(done)
        else:
            node.append(token[1:-1] if token[0] == '"' else token)
    return node[0]


def _all(node, name):
    return [c for c in node if isinstance(c, list) and c and c[0] == name]


def _one(node, name):
    found = _all(node, name)
    return found[0] if found else None


def _xy(node):
    return float(node[1]), float(node[2])


def _arc(start, mid, end, step=0.2):
    """Points along the circle through three points, without the end point."""
    (ax, ay), (bx, by), (cx, cy) = start, mid, end
    d = 2 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by))
    ux = ((ax**2 + ay**2) * (by - cy) + (bx**2 + by**2) * (cy - ay) + (cx**2 + cy**2) * (ay - by)) / d
    uy = ((ax**2 + ay**2) * (cx - bx) + (bx**2 + by**2) * (ax - cx) + (cx**2 + cy**2) * (bx - ax)) / d
    r = math.hypot(ax - ux, ay - uy)
    a0, a1, a2 = (math.atan2(y - uy, x - ux) for x, y in (start, mid, end))
    turn = (a2 - a0) % (2 * math.pi)
    if (a1 - a0) % (2 * math.pi) > turn:  # the middle point lies the other way round
        turn -= 2 * math.pi
    n = max(2, int(abs(turn) * r / step))
    return [(ux + r * math.cos(a0 + turn * i / n), uy + r * math.sin(a0 + turn * i / n)) for i in range(n)]


def _area(loop):
    return abs(sum(x0 * y1 - x1 * y0 for (x0, y0), (x1, y1) in zip(loop, loop[1:] + loop[:1]))) / 2


def _drill(pad):
    drill = _one(pad, "drill")
    if drill[1] == "oval":
        w, h = map(float, drill[2:4])
    else:
        w = h = float(drill[1])
    r, d = min(w, h) / 2, abs(w - h) / 2
    right = _arc((d, -r), (d + r, 0), (d, r))
    if d:
        right.append((d, r))
    shape = right + [(-x, -y) for x, y in right]
    return shape if w >= h else [(-y, x) for x, y in shape]


class Board:
    def __init__(self, path):
        self._pcb = _parse(open(path).read())
        pieces = []
        for line in _all(self._pcb, "gr_line"):
            if _one(line, "layer")[1] == "Edge.Cuts":
                pieces.append([_xy(_one(line, "start")), _xy(_one(line, "end"))])
        for arc in _all(self._pcb, "gr_arc"):
            if _one(arc, "layer")[1] == "Edge.Cuts":
                start, mid, end = (_xy(_one(arc, k)) for k in ("start", "mid", "end"))
                pieces.append(_arc(start, mid, end) + [end])
        for kind in ("gr_rect", "gr_circle", "gr_poly", "gr_curve"):
            if any(_one(shape, "layer")[1] == "Edge.Cuts" for shape in _all(self._pcb, kind)):
                raise ValueError(f"{path}: a {kind} on Edge.Cuts; this reader knows lines and arcs only")
        loops = _chain(pieces)
        xs, ys = [x for loop in loops for x, _ in loop], [y for loop in loops for _, y in loop]
        self._origin = (min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2
        loops = sorted(([self._point(p) for p in loop] for loop in loops), key=_area, reverse=True)
        self.outline, self.openings = loops[0], loops[1:]
        self._parts = {}
        for fp in _all(self._pcb, "footprint"):
            ref = next(p[2] for p in _all(fp, "property") if p[1] == "Reference")
            self._parts[ref] = fp
            if any(pad[2] == "np_thru_hole" for pad in _all(fp, "pad")):
                self.openings.extend(self.part(ref)["holes"])

    def _point(self, p):
        return p[0] - self._origin[0], self._origin[1] - p[1]

    def fills(self, layer, net="GND"):
        """The filled copper of a net on a layer, as closed polygons. KiCad stores a fill with
        holes as one outline that runs into each hole and back along the same line."""
        out = []
        for zone in _all(self._pcb, "zone"):
            zone_net = _one(zone, "net")
            if zone_net is None or zone_net[-1] != net:
                continue
            for fill in _all(zone, "filled_polygon"):
                if _one(fill, "layer")[1] == layer:
                    out.append([self._point(_xy(p)) for p in _one(fill, "pts")[1:]])
        return out

    def keepout(self, name_start):
        """Corners (x0, y0, x1, y1) of the rule area whose name starts with `name_start`."""
        for zone in _all(self._pcb, "zone"):
            name = _one(zone, "name")
            if name and name[1].startswith(name_start) and _one(zone, "keepout"):
                pts = [self._point(_xy(p)) for p in _one(_one(zone, "polygon"), "pts")[1:]]
                return (min(x for x, _ in pts), min(y for _, y in pts), max(x for x, _ in pts), max(y for _, y in pts))
        raise KeyError(name_start)

    def part(self, ref):
        """A part: `pads` maps a pad number to its copper shapes (polygons), `nets` to its net,
        `copper` are its drawn copper shapes, `body` the corners (x0, y0, x1, y1) of its outline on the
        fabrication layer, `front` whether it sits on the front."""
        fp = self._parts[ref]
        at = _one(fp, "at")
        turn = math.radians(float(at[3])) if len(at) > 3 else 0.0

        def place(local, angle=turn):
            # KiCad turns counter-clockwise on a screen whose y points down.
            x = at_x + local[0] * math.cos(angle) + local[1] * math.sin(angle)
            y = at_y - local[0] * math.sin(angle) + local[1] * math.cos(angle)
            return self._point((x, y))

        at_x, at_y = _xy(at)
        pads, nets, holes = {}, {}, []
        for pad in _all(fp, "pad"):
            if not any(layer.endswith(".Cu") for layer in _one(pad, "layers")[1:]):
                continue
            pad_at = _one(pad, "at")
            centre = _xy(pad_at)
            hole = pad[2] == "np_thru_hole"
            if pad[3] == "custom":
                if len(pad_at) > 3 and abs(math.radians(float(pad_at[3])) - turn) > 1e-9:
                    raise ValueError(f"{ref}: a custom pad turned within its part; this reader does not turn its copper")
                shapes = [[(centre[0] + x, centre[1] + y) for x, y in (_xy(p) for p in _one(poly, "pts")[1:])]
                          for poly in _all(_one(pad, "primitives"), "gr_poly")]
            else:
                # The pad's own angle includes the part's; within the part it is the difference.
                own = math.radians(float(pad_at[3])) - turn if len(pad_at) > 3 else 0.0
                w, h = (v / 2 for v in _xy(_one(pad, "size")))
                outline = _drill(pad) if hole else ((-w, -h), (w, -h), (w, h), (-w, h))
                shapes = [[(centre[0] + x * math.cos(own) + y * math.sin(own), centre[1] - x * math.sin(own) + y * math.cos(own))
                           for x, y in outline]]
            if hole:
                holes.append([place(p) for p in shapes[0]])
                continue
            pads.setdefault(pad[1], []).extend([place(p) for p in shape] for shape in shapes)
            if _one(pad, "net"):
                nets[pad[1]] = _one(pad, "net")[-1]
        copper = [[place(_xy(p)) for p in _one(poly, "pts")[1:]]
                  for poly in _all(fp, "fp_poly") if _one(poly, "layer")[1].endswith(".Cu")]
        fab = []
        for kind in ("fp_rect", "fp_line"):
            for shape in _all(fp, kind):
                if _one(shape, "layer")[1].endswith(".Fab"):
                    fab += [place(_xy(_one(shape, "start"))), place(_xy(_one(shape, "end")))]
        body = (min(x for x, _ in fab), min(y for _, y in fab), max(x for x, _ in fab), max(y for _, y in fab)) if fab else None
        return {"pads": pads, "nets": nets, "copper": copper, "body": body, "front": _one(fp, "layer")[1] == "F.Cu",
                "at": self._point((at_x, at_y)), "holes": holes}


def _chain(pieces, tolerance=1e-3):
    """Joins lines and arcs that share end points into closed loops."""
    loops = []
    pieces = [list(p) for p in pieces]
    while pieces:
        loop = pieces.pop()
        while math.dist(loop[0], loop[-1]) > tolerance:
            for i, piece in enumerate(pieces):
                if math.dist(piece[0], loop[-1]) <= tolerance:
                    loop += pieces.pop(i)[1:]
                    break
                if math.dist(piece[-1], loop[-1]) <= tolerance:
                    loop += pieces.pop(i)[-2::-1]
                    break
            else:
                raise ValueError("the board outline is not closed")
        loops.append(loop[:-1])
    return loops


def bounds(shape):
    return (min(x for x, _ in shape), min(y for _, y in shape), max(x for x, _ in shape), max(y for _, y in shape))


def clipped(shape, x0, y0, x1, y1):
    """The part of a polygon inside a rectangle; no points if there is none. Where that part is
    in several pieces, lines of no width along the rectangle's edge join them."""
    for axis, limit, sign in ((0, x0, 1), (0, x1, -1), (1, y0, 1), (1, y1, -1)):
        out = []
        for a, b in zip(shape, shape[1:] + shape[:1]):
            da, db = sign * (a[axis] - limit), sign * (b[axis] - limit)
            if da >= 0:
                out.append(a)
            if da * db < 0:
                t = da / (da - db)
                out.append((a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])))
        shape = out
    return shape
