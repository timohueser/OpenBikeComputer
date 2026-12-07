"""stability_edit.py NEW.pbf OLD.pbf SEED ADDED MOVED RETAGGED: an older state of NEW, for
`stability.sh`. ADDED minor ways of NEW are missing in OLD, MOVED nodes lie about 3 m away, and
RETAGGED ways have another surface. The places are random. Needs the Python package `osmium`."""
import random, sys, osmium

src, out, seed, added, moved, retagged = sys.argv[1], sys.argv[2], *map(int, sys.argv[3:7])
MINOR = {'footway', 'path', 'service', 'track', 'steps', 'cycleway'}

class Scan(osmium.SimpleHandler):
    def __init__(self):
        super().__init__(); self.minor, self.ways, self.nodes = [], [], set()
    def way(self, o):
        self.ways.append(o.id); self.nodes.update(r.ref for r in o.nodes)
        if o.tags.get('highway') in MINOR: self.minor.append(o.id)

scan = Scan(); scan.apply_file(src)
rng = random.Random(seed)
drop = set(rng.sample(scan.minor, added))
rest = [w for w in scan.ways if w not in drop]
retag = set(rng.sample(rest, retagged))
move = set(rng.sample(sorted(scan.nodes), moved))

class Write(osmium.SimpleHandler):
    def __init__(self, writer):
        super().__init__(); self.writer = writer
    def node(self, o):
        if o.id in move:
            lon, lat = o.location.lon + rng.choice([-4e-5, 4e-5]), o.location.lat + rng.choice([-3e-5, 3e-5])
            o = o.replace(location=osmium.osm.Location(lon, lat))
        self.writer.add_node(o)
    def way(self, o):
        if o.id in drop: return
        if o.id in retag:
            tags = dict(o.tags)
            tags['surface'] = 'gravel' if tags.get('surface') != 'gravel' else 'asphalt'
            o = o.replace(tags=tags)
        self.writer.add_way(o)
    def relation(self, o):
        self.writer.add_relation(o)

writer = osmium.SimpleWriter(out)
Write(writer).apply_file(src)
writer.close()
print(f"{out}: {added} ways added since, {moved} nodes moved, {retagged} ways retagged")
