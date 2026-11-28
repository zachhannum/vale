"""Draws img/heights-8bit.png, the 8-bit heightmap of the new world form, from the heightmap of isotherm-app.

Usage: python3 gen/heights.py docs/mockups/isotherm
"""
import os
import sys

from PIL import Image, ImageOps

d = sys.argv[1] if len(sys.argv) > 1 else "."
root = os.path.abspath(os.path.join(d, "..", "..", ".."))
src = Image.open(os.path.join(root, "crates", "isotherm-app", "data", "earth.png"))
img = ImageOps.autocontrast(src.convert("I").point(lambda v: v / 256).convert("L").resize((760, 380), Image.LANCZOS))
os.makedirs(os.path.join(d, "img"), exist_ok=True)
img.save(os.path.join(d, "img", "heights-8bit.png"))
