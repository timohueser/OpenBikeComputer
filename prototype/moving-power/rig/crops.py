# crops.py OUT X Y W H ZOOM COLS DIR NAMES… : the same piece of each picture, enlarged without smoothing, with its name
import sys
from PIL import Image, ImageDraw, ImageFont
out, x, y, w, h, z, cols, d = sys.argv[1], *map(int, sys.argv[2:8]), sys.argv[8]; names = sys.argv[9:]
f = ImageFont.truetype('/System/Library/Fonts/Helvetica.ttc', 26)
rows = -(-len(names) // cols); sheet = Image.new('RGB', (cols * (w * z + 8), rows * (h * z + 40)), 'white'); draw = ImageDraw.Draw(sheet)
for i, n in enumerate(names):
    im = Image.open(f'{d}/{n}.png').convert('RGB').crop((x, y, x + w, y + h)).resize((w * z, h * z), Image.NEAREST)
    a, b = (i % cols) * (w * z + 8), (i // cols) * (h * z + 40); draw.text((a + 6, b + 6), n, fill='black', font=f); sheet.paste(im, (a, b + 38))
sheet.save(out); print(sheet.size)
