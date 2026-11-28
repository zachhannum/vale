"""Draws img/flat-koppen-vector.png, the GeoJSON preview of the export form: flat class fills with outlines.

Usage: python3 gen/vector.py docs/mockups/isotherm
"""
import sys
from PIL import Image, ImageFilter
d = sys.argv[1]
src = Image.open(d + '/assets/flat-koppen.png').convert('RGB').resize((600, 300), Image.NEAREST)
q = src.quantize(colors=24, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE).convert('RGB').filter(ImageFilter.ModeFilter(5))
ocean = (30, 37, 46)
fill = Image.blend(Image.new('RGB', q.size, ocean), q, 0.38)
e = q.convert('L').filter(ImageFilter.FIND_EDGES).point(lambda v: 255 if v > 0 else 0)
e = e.resize((1200, 600), Image.NEAREST).filter(ImageFilter.GaussianBlur(0.6)).point(lambda v: min(255, v * 2))
out = fill.resize((1200, 600), Image.NEAREST)
out = Image.composite(Image.new('RGB', out.size, (235, 238, 240)), out, e.point(lambda v: int(v * 0.85)))
out.save(d + '/img/flat-koppen-vector.png')
print(out.size)
