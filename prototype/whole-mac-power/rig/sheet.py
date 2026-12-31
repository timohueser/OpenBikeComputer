# sheet.py OUT COLS W FILE... : small pictures side by side
import sys
from PIL import Image
out, cols, w, files = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4:]
ims = [Image.open(f).convert('RGB') for f in files]; h = round(w * ims[0].height / ims[0].width)
sheet = Image.new('RGB', (cols * w, h * -(-len(ims) // cols)))
for i, im in enumerate(ims): sheet.paste(im.resize((w, h), Image.LANCZOS), ((i % cols) * w, (i // cols) * h))
sheet.save(out)
