#!/usr/bin/env python3
"""Makes every icon file from icon.svg and small.svg.

Run it after changing either. It needs rsvg-convert: `brew install librsvg` on a Mac,
or the package librsvg2-bin on Debian and Ubuntu.
"""

import struct
import subprocess
from pathlib import Path

HERE = Path(__file__).parent
# On a Mac, icons leave room around them. Elsewhere they fill their square.
MARGIN = 'viewBox="0 0 1024 1024"'
NO_MARGIN = 'viewBox="100 100 824 824"'
# Up to this many pixels, the drawing with fewer parts is clearer.
SMALL = 32


def draw(pixels, margin):
    """One size, as the bytes of a PNG."""
    svg = (HERE / ("small.svg" if pixels <= SMALL else "icon.svg")).read_text()
    assert MARGIN in svg
    if not margin:
        svg = svg.replace(MARGIN, NO_MARGIN)
    size = ["-w", str(pixels), "-h", str(pixels)]
    result = subprocess.run(
        ["rsvg-convert", *size], input=svg.encode(), stdout=subprocess.PIPE, check=True
    )
    return result.stdout


def icns():
    """All sizes a Mac asks for: the type of each part, its length, and a PNG."""
    types = {
        "icp4": 16,
        "icp5": 32,
        "ic11": 32,  # 16 points on a sharp screen, and so on
        "ic12": 64,
        "ic07": 128,
        "ic13": 256,
        "ic08": 256,
        "ic14": 512,
        "ic09": 512,
        "ic10": 1024,
    }
    parts = b""
    for name, pixels in types.items():
        png = draw(pixels, margin=True)
        parts += name.encode() + struct.pack(">I", len(png) + 8) + png
    return b"icns" + struct.pack(">I", len(parts) + 8) + parts


def ico():
    """All sizes Windows asks for: a list of them, then the PNGs."""
    sizes = [16, 24, 32, 48, 64, 128, 256]
    images = [draw(pixels, margin=False) for pixels in sizes]
    at = 6 + 16 * len(sizes)
    entries = b""
    for pixels, png in zip(sizes, images):
        # 256 doesn't fit in a byte, and is written as 0.
        side = pixels % 256
        entries += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(png), at)
        at += len(png)
    return struct.pack("<HHH", 0, 1, len(sizes)) + entries + b"".join(images)


(HERE / "icon.icns").write_bytes(icns())
(HERE / "icon.ico").write_bytes(ico())
(HERE / "mac.png").write_bytes(draw(512, margin=True))
for pixels in [32, 64, 128, 256, 512]:
    (HERE / f"{pixels}x{pixels}.png").write_bytes(draw(pixels, margin=False))
