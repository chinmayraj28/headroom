#!/usr/bin/env python3
"""Regenerates the Windows and Linux icons from assets/icon.png. Needs Pillow.

The macOS artwork has a wide clear margin; the other systems expect the icon to
fill its square, so the margin is trimmed first.

    scripts/make-icons.py
"""

import re
from pathlib import Path

from PIL import Image

root = Path(__file__).resolve().parent.parent
linux = root / "packaging/linux/icons/hicolor"
# The part of the 1024 pixel artwork that is kept: the tile and its shadow.
left, top, side = 80, 80, 864

art = Image.open(root / "assets/icon.png").convert("RGBA")
art = art.crop((left, top, left + side, top + side))


def scaled(size):
    return art.resize((size, size), Image.Resampling.LANCZOS)


ico_sizes = [256, 64, 48, 32, 24, 16]
images = [scaled(size) for size in ico_sizes]
images[0].save(
    root / "packaging/windows/headroom.ico",
    sizes=[(size, size) for size in ico_sizes],
    append_images=images[1:],
)

for size in (32, 48, 64, 128, 256, 512):
    folder = linux / f"{size}x{size}/apps"
    folder.mkdir(parents=True, exist_ok=True)
    scaled(size).save(folder / "headroom.png", optimize=True)

svg = (root / "assets/icon.svg").read_text()
svg = re.sub(
    r'width="1024" height="1024" viewBox="0 0 1024 1024"',
    f'width="{side}" height="{side}" viewBox="{left} {top} {side} {side}"',
    svg,
    count=1,
)
(linux / "scalable/apps").mkdir(parents=True, exist_ok=True)
(linux / "scalable/apps/headroom.svg").write_text(svg)
