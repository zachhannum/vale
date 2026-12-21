#!/usr/bin/env python3
"""Fails if a pixel of a raw Android screenshot has the color of the left edge.

The input is the output of `adb exec-out screencap`: a header of 16 bytes
with the width and the height, and then RGBA pixels. The pixel is at x, y,
or in the middle of the screen if no point is given. The globe workspace
shows the globe in the middle of the screen, on the background.

With `drawn`, the script fails if the left edge is black. The splash screen
is black, and the background of the app is not.

Usage: android-globe.py <raw screenshot> [x y | drawn]
"""

import struct
import sys

data = open(sys.argv[1], "rb").read()
width, height = struct.unpack_from("<II", data)


def pixel(x, y):
    i = 16 + 4 * (y * width + x)
    return data[i : i + 3]


if sys.argv[2:] == ["drawn"]:
    edge = pixel(20, height // 2)
    print(f"Screen {width} x {height}: left edge {tuple(edge)}")
    sys.exit(1 if max(edge) == 0 else 0)
if len(sys.argv) == 4:
    x, y = int(sys.argv[2]), int(sys.argv[3])
else:
    x, y = width // 2, height // 2
corner = pixel(20, height // 2)
point = pixel(x, y)
distance = max(abs(a - b) for a, b in zip(corner, point))
print(f"Screen {width} x {height}: ({x}, {y}) {tuple(point)}, left edge {tuple(corner)}")
if distance < 16:
    sys.exit(1)
