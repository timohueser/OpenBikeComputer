"""The border of a country: its `admin_level=2` boundary relation in OpenStreetMap, as rings.

A Geofabrik extract is cut at its polygon, so it holds the rings of the relation that it reaches;
a ring elsewhere, such as one of France's overseas regions, is absent. Every ring that the extracts
hold must close: a member way that they lack leaves an end that no other way meets, and the build
refuses it. A point is inside the border when an odd number of rings hold it, so an enclave, and an
enclave within one (Baarle), needs no roles. Three passes read relations, then the member ways,
then their nodes, so memory holds only the border.
"""

from collections import defaultdict
from pathlib import Path

import osmium

from .lattice import Refuse

# A location in OSM's integer unit: 1e-7 degree.
UNIT = 10_000_000


def newest(extracts, kind, keep, wanted=None):
    """`keep(object)` of each object of `kind` in the extracts, the newest version of each id."""

    found = {}
    for path in extracts:
        reader = osmium.FileProcessor(osmium.io.File(str(path), "pbf"), kind)
        if wanted is not None:
            reader = reader.with_filter(osmium.filter.IdFilter(wanted))
        for item in reader:
            if item.id not in found or item.version > found[item.id][0]:
                found[item.id] = (item.version, keep(item))
    return found


def build(code: str, extracts) -> tuple[str, list[list[tuple[int, int]]]]:
    """The name of the relation of country `code` (ISO 3166-1 alpha-2) and its rings, each a closed
    list of (lon, lat) in `UNIT`."""

    def country(relation):
        tags = relation.tags
        if (tags.get("ISO3166-1:alpha2") != code or tags.get("admin_level") != "2"
                or tags.get("boundary") != "administrative" or tags.get("type") != "boundary"):
            return None
        return [member.ref for member in relation.members if member.type == "w"]

    relations = {relation: found for relation, found in newest(extracts, osmium.osm.RELATION, country).items()
                 if found[1] is not None}
    if len(relations) != 1:
        raise Refuse(f"the extracts {', '.join(map(str, extracts))} hold {len(relations)} boundary relations with "
                     f"ISO3166-1:alpha2={code} and admin_level=2, not one")
    [(relation, (version, members))] = relations.items()
    name = f"{code} relation {relation} version {version}"
    ways = newest(extracts, osmium.osm.WAY, lambda way: [node.ref for node in way.nodes], set(members))
    ways = {way: nodes for way, (_, nodes) in sorted(ways.items())}
    places = newest(extracts, osmium.osm.NODE, lambda node: (node.location.x, node.location.y),
                    {node for nodes in ways.values() for node in nodes})
    places = {node: place for node, (_, place) in places.items()}
    if not ways:
        raise Refuse(f"{name}: the extracts hold none of its ways")
    lacking = {node for nodes in ways.values() for node in nodes} - places.keys()
    if lacking:
        raise Refuse(f"{name}: the extracts lack {len(lacking)} nodes of its ways, such as {min(lacking)}")
    ends = defaultdict(list)
    for way, nodes in ways.items():
        ends[nodes[0]].append(way)
        ends[nodes[-1]].append(way)
    open_ends = sorted(node for node, at in ends.items() if len(at) % 2)
    if open_ends:
        where = ", ".join(f"{places[node][0] / UNIT:.5f} {places[node][1] / UNIT:.5f}" for node in open_ends[:4])
        raise Refuse(f"{name}: {len(open_ends)} ends of its ways meet no other way, at {where}: the extracts "
                     "lack a way of a ring they reach")
    rings, used = [], set()
    for first in ways:
        if first in used:
            continue
        used.add(first)
        ring = list(ways[first])
        while ring[-1] != ring[0]:
            way = min(way for way in ends[ring[-1]] if way not in used)
            used.add(way)
            nodes = ways[way] if ways[way][0] == ring[-1] else ways[way][::-1]
            ring.extend(nodes[1:])
        rings.append([places[node] for node in ring])
    return name, rings


def write(path: Path, name: str, rings) -> None:
    """The rings as an Osmosis polygon file whose first line is `name`."""

    lines = [name]
    for k, ring in enumerate(rings, 1):
        lines.append(str(k))
        lines.extend(f"   {x / UNIT:.7f} {y / UNIT:.7f}" for x, y in ring)
        lines.append("END")
    lines.append("END")
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
