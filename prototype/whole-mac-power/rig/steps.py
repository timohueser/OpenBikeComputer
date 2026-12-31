# steps.py DIR NAME... : the step from each picture of a stop to the next one, how far each is from the finished picture, and its detail
import sys, numpy as np
from PIL import Image
d, names = sys.argv[1], sys.argv[2:]
load = lambda p: np.asarray(Image.open(p).convert('RGB'), dtype=np.float32)
fine = lambda a: float(np.abs(a[1:-1, 1:-1] - 0.25 * (a[:-2, 1:-1] + a[2:, 1:-1] + a[1:-1, :-2] + a[1:-1, 2:])).mean())
import os
for n in names:
    order = ['59', '60'] + [f'stop{k}' for k in range(1, 40)] + ['rest']
    files = [(k, f'{d}/{n}-{k}.png') for k in order if os.path.exists(f'{d}/{n}-{k}.png')]
    end = load(f'{d}/{n}-rest.png'); f0 = fine(end); last = None
    print(n)
    for k, p in files:
        a = load(p); step = '' if last is None else f'{np.sqrt(((a-last)**2).mean()):6.2f}'
        light = '' if last is None else f'{(a-last).mean():+6.2f}'
        print(f'  {k:7} step {step:>6}  lighter by {light:>6}  off the finished {np.sqrt(((a-end)**2).mean()):6.2f}  detail {100*fine(a)/f0:4.0f}%'); last = a
