#!/usr/bin/env python3
# ab.py SECONDS FLIGHTS "label|js" "label|js" ... [--rounds N] : flies each variant on each flight in turn, forward then backward, and prints watts, frames and pass times.
import json, subprocess, sys, time, urllib.request, os
from users import spent
port = os.environ.get('SERVE', '9541')
def cmd(path, body=''):
    with urllib.request.urlopen(urllib.request.Request(f'http://127.0.0.1:{port}/{path}', data=body.encode()), timeout=400) as r: return r.read().decode().strip()
def viewer_busy():
    try: return urllib.request.urlopen('http://127.0.0.1:9560/busy', timeout=2).read() == b'true'
    except OSError: return False
args = sys.argv[1:]; rounds = 2; lap = 40
if '--rounds' in args: i = args.index('--rounds'); rounds = int(args[i+1]); del args[i:i+2]
if '--lap' in args: i = args.index('--lap'); lap = float(args[i+1]); del args[i:i+2]
seconds, flights, variants = float(args[0]), args[1].split(','), [v.split('|', 1) for v in args[2:]]
out = open(os.environ.get('OUT', '/dev/null'), 'a')
def children(pid): return [int(x) for x in subprocess.run(['pgrep', '-P', str(pid)], capture_output=True, text=True).stdout.split()]
def under(pid): return {pid}.union(*(under(c) for c in children(pid)))
own = set().union(*(under(int(x)) for x in subprocess.run(['pgrep', '-f', 'node rig.mjs'], capture_output=True, text=True).stdout.split()))
def shares(a, b, s):  # percent of the time on the graphics chip: mine, the other programs', the largest of them
    d = {k: 100 * (b[k] - a.get(k, 0)) / 1e9 / s for k in b}; others = {k: v for k, v in d.items() if k[0] not in own}
    top = max(others, key=others.get, default=None)
    guests = sum(v for k, v in others.items() if not k[1].startswith(('WindowServer', 'Sim', 'Claude')))
    return sum(v for k, v in d.items() if k[0] in own), sum(others.values()), guests
first = int(os.environ.get('FIRST', 0))
for flight in flights:
    rows = {}
    for r in range(first, first + rounds):
        for label, js in (variants if r % 2 == 0 else variants[::-1]):
            for attempt in range(4):
                while viewer_busy(): cmd('run', 'stop(); return 1'); time.sleep(5)  # the owner flies in the viewer: leave them the chip
                e = cmd('run', f"{js}; fly('{flight}', {lap}); await sleep(2000); count(); return performance.now()")
                t0, a = time.time(), spent(); m = json.loads(cmd('meter', json.dumps({'s': seconds, 'label': label}))); mine, others, guests = shares(a, spent(), time.time() - t0)
                f = json.loads(cmd('run', f"const c = count(); return sum(c, {e})"))
                if guests < 12: break
                print(f'      {label}: another program took {guests:.0f} %, again', flush=True)
            row = {'flight': flight, 'variant': label, 'round': r, **{k: m[k] for k in ('gpuW', 'systemW', 'cpuW', 'gpuActive', 'gpuUse', 'states')}, 'mine': mine, 'others': others, 'guests': guests, **f}
            rows.setdefault(label, []).append(row); out.write(json.dumps(row) + '\n'); out.flush()
            print(f"{flight:5} {label:<16} r{r} gpu {m['gpuW']:5.2f} W  mac {m['systemW']:5.1f} W  cpu {m['cpuW']:4.2f} W  fps {f['fps']:5.1f}  passes {f['gpuMs']:5.2f} ms  mine {mine:3.0f}% others {others:3.0f}%  {m['states']}", flush=True)
    base = None
    for label, _ in variants:
        w = sum(x['gpuW'] for x in rows[label]) / len(rows[label]); s = sum(x['systemW'] for x in rows[label]) / len(rows[label])
        base = base or w; print(f"   = {flight:5} {label:<16} {w:5.2f} W  {100*(w/base-1):+5.0f} %   mac {s:5.1f} W")
cmd('run', 'stop(); return 1')
