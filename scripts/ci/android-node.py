#!/usr/bin/env python3
"""Prints the middle of a view in a dump of `uiautomator`, as `x y`.

Usage: android-node.py <dump.xml> <attribute> <value>

The value of the attribute contains <value>, without regard to case. The
script fails if no view has it.
"""

import re
import sys
import xml.etree.ElementTree as ET


def middle(root, attribute, value):
    """The middle of the first view, or None."""
    for node in root.iter("node"):
        if value.lower() in node.get(attribute, "").lower():
            left, top, right, bottom = map(int, re.findall(r"-?\d+", node.get("bounds")))
            if right > left and bottom > top:
                return (left + right) // 2, (top + bottom) // 2
    return None


if __name__ == "__main__":
    try:
        found = middle(ET.parse(sys.argv[1]).getroot(), sys.argv[2], sys.argv[3])
    except ET.ParseError:
        found = None
    if found is None:
        sys.exit(1)
    print(*found)
