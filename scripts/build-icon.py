#!/usr/bin/env python3
"""Builds the app icon files in src-tauri/icons from the drawings in design/icon.

    npm ci && scripts/build-icon.py

The 16 and 32 pixel sizes have their own drawings, because the full one blurs when shrunk that far.
"""

import struct
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "design/icon"
ICONS = ROOT / "src-tauri/icons"

DRAWINGS = {
    "icon-16.svg": [16],
    "icon-32.svg": [32],
    "icon.svg": [64, 128, 256, 512, 1024],
}

# Each icns entry type and its size in pixels. ic11 to ic14 are the Retina versions of 16 to 256.
ICNS = [
    ("icp4", 16),
    ("ic11", 32),
    ("icp5", 32),
    ("ic12", 64),
    ("ic07", 128),
    ("ic13", 256),
    ("ic08", 256),
    ("ic14", 512),
    ("ic09", 512),
    ("ic10", 1024),
]


def render(drawing: str, sizes: list[int]) -> dict[int, bytes]:
    with tempfile.TemporaryDirectory() as out:
        command = ["npx", "tauri", "icon", str(SOURCE / drawing), "--output", out]
        for size in sizes:
            command += ["--png", str(size)]
        subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
        return {size: (Path(out) / f"{size}x{size}.png").read_bytes() for size in sizes}


def icns(images: dict[int, bytes]) -> bytes:
    entries = b"".join(
        kind.encode() + struct.pack(">I", len(images[size]) + 8) + images[size] for kind, size in ICNS
    )
    return b"icns" + struct.pack(">I", len(entries) + 8) + entries


def main() -> None:
    images: dict[int, bytes] = {}
    for drawing, sizes in DRAWINGS.items():
        images |= render(drawing, sizes)
    (ICONS / "32x32.png").write_bytes(images[32])
    (ICONS / "128x128.png").write_bytes(images[128])
    (ICONS / "icon.png").write_bytes(images[512])
    (ICONS / "icon.icns").write_bytes(icns(images))


if __name__ == "__main__":
    main()
