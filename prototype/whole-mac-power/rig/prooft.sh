#!/bin/sh
# proof.sh NAMES : how many pixels of the canvas each variant changes in the resting picture at the present view
D=../../work/proof; mkdir -p $D; ./cmd.sh run "stop(); return 1" >/dev/null
for v in "" $* ""; do ./cmd.sh run "use();twice(${v:+1}); await sleep(900); await trailView.waitForIdle(); await sleep(150); return 1" >/dev/null; ./cmd.sh shot $PWD/$D/${v:-plain$n}.png >/dev/null; n=2; done
uv run -q --offline --no-project --with pillow --with numpy python - $D $* <<'P'
import sys, numpy as np
from PIL import Image
d, names = sys.argv[1], sys.argv[2:]
a = lambda n: np.asarray(Image.open(f'{d}/{n}.png').convert('RGB')).astype(int)
p = a('plain')
for n in names + ['plain2']:
    e = np.abs(a(n) - p).max(2); print(f'{n:12} over 0: {100*(e>0).mean():6.2f} %  over 8: {100*(e>8).mean():6.3f} %  mean {e.mean():.3f}  max {e.max()}')
P
