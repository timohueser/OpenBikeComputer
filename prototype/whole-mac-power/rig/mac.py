# mac.py ROUNDS SECONDS FLIGHT LAP "label|js" ... : what each variant costs the whole Mac (SMC PSTR), beside the graphics chip and the browser's processor time (meter0).
# Fitted over all turns: watts = still + the variant's + a share per core that the other programs keep busy. "still" stops the flight.
import json, subprocess, sys, time, os, urllib.request, random
import numpy as np, ctypes
_c = ctypes.CDLL(None); _h = _c.mach_host_self()
def busy():  # seconds that all the cores together worked
    t = (ctypes.c_uint * 4)(); n = ctypes.c_uint(4); _c.host_statistics(_h, 3, t, ctypes.byref(n)); return (t[0] + t[1] + t[3]) / 100
def cmd(b): return urllib.request.urlopen(urllib.request.Request('http://127.0.0.1:9541/run', data=b.encode()), timeout=100).read().decode()
def smc(): return float(subprocess.run(['../viewer/smc', 'PSTR'], capture_output=True, text=True).stdout.split('=')[1])
R, S, F, LAP, V = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3], sys.argv[4], [v.split('|', 1) for v in sys.argv[5:]]
root = subprocess.run(['pgrep', '-f', 'node rig.mjs'], capture_output=True, text=True).stdout.split()[0]; rows = []; random.seed(1)
for r in range(R):
    for k in random.sample(range(len(V)), len(V)):
        l, js = V[k]; cmd(f"{js}; {'stop()' if l == 'still' else f'fly(`{F}`, {LAP})'}; return 1"); time.sleep(2)
        m = subprocess.Popen(['../viewer/meter0', str(S)], stdout=subprocess.PIPE, text=True, env={**os.environ, 'ROOT': root}); time.sleep(1); xs = []; b0, t0 = busy(), time.time()
        while m.poll() is None: xs.append(smc()); time.sleep(0.5)
        cores = (busy() - b0) / (time.time() - t0); j = json.loads(m.stdout.read()); rows.append((k, np.mean(xs), j['gpuW'], j['cpuW'], cores - j['cpuPct'] / 100)); open('../../work/mac.jsonl', 'a').write(json.dumps([F, l, *rows[-1]]) + '\n')
cmd('stop(); return 1'); a = np.array(rows); k = a[:, 0].astype(int); n = len(V)
X = np.column_stack([np.ones(len(a)), *[(k == i).astype(float) for i in range(1, n)], a[:, 4]]); w = np.ones(len(a))
for _ in range(30):  # robust: a turn far off the fit counts less
    b = np.linalg.lstsq(X * w[:, None], a[:, 1] * w, rcond=None)[0]; e = np.abs(a[:, 1] - X @ b); s = 1.48 * np.median(e) + 1e-6; w = np.sqrt(1 / np.maximum(1, e / (1.3 * s)))
cov = np.linalg.pinv((X * w[:, None]).T @ (X * w[:, None])) * s * s
print(f"{F}: still at {b[0]:.1f} W + {b[-1]:.2f} per busy core of others (they took {np.median(a[:,4]):.1f}); scatter {s:.1f}")
for i, (l, _) in enumerate(V): print(f"  {l:18} {'' if not i else f'{b[i]:+5.2f} ±{cov[i, i] ** 0.5:.2f} W on the Mac'}  gpu {np.median(a[k == i, 2]):5.2f}  own cpu {np.median(a[k == i, 3]):5.2f}", flush=True)
