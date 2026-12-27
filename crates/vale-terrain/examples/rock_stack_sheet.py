"""rock_stack_sheet.py OUT WIDTH TITLE HEADS ROW...

A row is "label|picture|picture|...", and "/" starts a new line in a label.
"""
import sys
from PIL import Image, ImageDraw, ImageFont

out, W, title, heads, *rows = sys.argv[1:]
W = int(W)
H = W * 560 // 760
F = lambda s: ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf', s)
rows = [r.split('|') for r in rows]
n = max(len(r) for r in rows) - 1
L = 170
im = Image.new('RGB', (L + n * (W + 8), 116 + len(rows) * (H + 8)), '#fbf9f5')
d = ImageDraw.Draw(im)
d.text((10, 8), title, fill='#222', font=F(24))
d.text((10, 46), 'Each picture is 930 km wide and 690 km high. A cut is from 0 m to 4,500 m. Grey: plain rock. Dark: hard. Light: soft.', fill='#666', font=F(15))
for i, t in enumerate(heads.split('|')):
    d.text((L + i * (W + 8) + 4, 82), t, fill='#444', font=F(17))
for j, r in enumerate(rows):
    y = 116 + j * (H + 8)
    d.multiline_text((10, y + 10), r[0].replace('/', '\n'), fill='#222', font=F(17))
    for i, p in enumerate(r[1:]):
        if p:
            tile = Image.open(f'target/rock-stack/{p}.png').resize((W, H), Image.LANCZOS)
            im.paste(tile, (L + i * (W + 8), y))
im.save(out)
