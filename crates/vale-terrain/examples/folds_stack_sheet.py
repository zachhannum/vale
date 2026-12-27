"""folds_stack_sheet.py OUT HEADS NOTE ROW...

HEADS is "head|head". A row is "label|panel|panel", and "/" starts a new line in a label.
"""
import sys
from PIL import Image, ImageDraw, ImageFont

out, heads, note, *rows = sys.argv[1:]
heads = heads.split('|')
F = lambda s: ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf', s)
L, G = 130, 8
W = (1600 - L) // len(heads) - G
W = min(W, 600)
H = W * 560 // 760
im = Image.new('RGB', (L + len(heads) * (W + G), 60 + len(rows) * (H + G)), '#fbf9f5')
d = ImageDraw.Draw(im)
d.text((10, 6), note, fill='#555', font=F(14))
for i, t in enumerate(heads):
    d.text((L + i * (W + G) + 4, 32), t, fill='#222', font=F(16))
for j, r in enumerate(rows):
    label, *panels = r.split('|')
    y = 60 + j * (H + G)
    d.multiline_text((8, y + 8), label.replace('/', '\n'), fill='#222', font=F(15))
    for i, p in enumerate(panels):
        tile = Image.open(p if '.' in p else f'target/folds-stack/{p}.png')
        im.paste(tile.convert('RGB').resize((W, H), Image.LANCZOS), (L + i * (W + G), y))
im.save(out)
