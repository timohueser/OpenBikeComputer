# passes.py FILE [FLIGHT] : mean time of each pass per variant, a column each
import json, sys
rows = [json.loads(l) for l in open(sys.argv[1])]
if len(sys.argv) > 2: rows = [r for r in rows if r['flight'] == sys.argv[2]]
v = list(dict.fromkeys(r['variant'] for r in rows)); names = sorted({p for r in rows for p in r['passes']}, key=lambda p: -max(r['passes'].get(p, 0) for r in rows))
mean = lambda l: sum(l) / len(l)
print(f"{'':12}" + ''.join(f'{x[:13]:>14}' for x in v))
for p in names: print(f'{p:12}' + ''.join(f"{mean([r['passes'].get(p, 0) for r in rows if r['variant'] == x]):14.2f}" for x in v))
for k in ('gpuMs', 'gpuW', 'systemW', 'fps'): print(f'{k:12}' + ''.join(f"{mean([r[k] for r in rows if r['variant'] == x]):14.2f}" for x in v))
