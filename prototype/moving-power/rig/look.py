# look.py DIR TRUTH NAMES… : how far moving frames are from the finished picture of the same view, and how sharp they are
import sys, numpy as np
from PIL import Image
d, truth, names = sys.argv[1], sys.argv[2], sys.argv[3:]
load = lambda n: np.asarray(Image.open(f'{d}/{n}.png').convert('RGB')).astype(np.float32)
luma = lambda a: a @ np.array([.299, .587, .114], np.float32)
def sharp(l):  # energy of the finest detail
    return float(np.mean(np.abs(l[1:-1, 1:-1] * 4 - l[:-2, 1:-1] - l[2:, 1:-1] - l[1:-1, :-2] - l[1:-1, 2:])))
t = load(truth); tl = luma(t); st = sharp(tl)
print(f"{'':28}{'off by':>8}{'worst 1%':>10}{'detail':>8}")
for n in names:
    a = load(n); e = np.abs(a - t).mean(2); l = luma(a)
    print(f'{n:28}{np.sqrt((e**2).mean()):8.2f}{np.percentile(e, 99):10.1f}{100*sharp(l)/st:7.0f}%')
