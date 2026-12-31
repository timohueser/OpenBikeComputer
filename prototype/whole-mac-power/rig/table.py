import json,sys,collections
d=collections.OrderedDict()
for l in open(sys.argv[1]):
    r=json.loads(l)
    if r['guests']>12: continue
    d.setdefault((r['flight'],r['variant']),[]).append(r)
base={}
import statistics as s
for (f,v),R in d.items():
    w=[r['gpuW'] for r in R]; p={k:s.mean(r['passes'].get(k,0) for r in R) for k in R[0]['passes']}; t=sum(p.values())
    base.setdefault(f,(s.median(w),t)); b=base[f]
    print(f"{f:6}{v:22} {s.median(w):5.2f} W ({s.median(w)-b[0]:+.2f})  {t:5.2f} ms ({t-b[1]:+.2f})  "+' '.join(f'{k[:9]}={x:.2f}' for k,x in p.items() if x>.05), [round(x,1) for x in w])
