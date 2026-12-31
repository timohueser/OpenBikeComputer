# Time on the graphics chip per process, from the driver's clients: who else uses it during a run.
import re, subprocess, time
def spent():
    out = subprocess.run(['ioreg', '-r', '-c', 'AGXDeviceUserClient', '-d', '1', '-w0'], capture_output=True, text=True).stdout
    total = {}
    for part in out.split('+-o AGXDeviceUserClient')[1:]:
        who = re.search(r'"IOUserClientCreator" = "pid (\d+), ([^"]*)"', part)
        if who: total[(int(who[1]), who[2])] = total.get((int(who[1]), who[2]), 0) + sum(int(x) for x in re.findall(r'"accumulatedGPUTime"=(\d+)', part))
    return total
def between(a, b, seconds): # percent of the time, per process
    d = {k: 100 * (b[k] - a.get(k, 0)) / 1e9 / seconds for k in b}
    return {f'{n} {p}': round(v, 1) for (p, n), v in sorted(d.items(), key=lambda x: -x[1]) if v > 0.3}
if __name__ == '__main__':
    t = time.time(); a = spent(); took = time.time() - t; time.sleep(4); print(f'({took:.2f} s to ask)', between(a, spent(), 4))
