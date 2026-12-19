#!/usr/bin/env python3
"""Fails if the middle of a raw Android screenshot has the color of the left edge.

The input is the output of `adb exec-out screencap`: a header of 16 bytes
with the width and the height, and then RGBA pixels. The globe workspace
shows the globe in the middle of the screen, on the background.
"""

import struct
import sys

data = open(sys.argv[1], "rb").read()
width, height = struct.unpack_from("<II", data)


def pixel(x, y):
    i = 16 + 4 * (y * width + x)
    return data[i : i + 3]


corner = pixel(20, height // 2)
center = pixel(width // 2, height // 2)
distance = max(abs(a - b) for a, b in zip(corner, center))
print(f"Screen {width} x {height}: center {tuple(center)}, left edge {tuple(corner)}")
if distance < 16:
    print("::error::The middle of the screen does not show the globe.")
    sys.exit(1)
