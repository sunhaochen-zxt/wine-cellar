#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Generate the small, OFL-licensed interface glyph fallback (needs fonttools).

Provide an installed NotoSansCJK-Regular.ttc 2.004 source. It is not downloaded
automatically. Use the Simplified Chinese face (index 2) and preserve OFL
copyright/name/license records, under a distinct derived font family.
"""
import argparse
import json
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    catalog = json.loads((root / "app/assets/l10n/zh_CN.json").read_text())
    chars = {c for value in catalog.values() for c in value if ord(c) >= 0x3000}
    chars.update("简体中文")
    # Include inline translated strings in independent engine panels. User
    # supplied names continue to use the installed CJK font fallback.
    for dart in (root / "app/lib").rglob("*.dart"):
        chars.update(c for c in dart.read_text()
                     if 0x3000 <= ord(c) <= 0x9fff or 0xff00 <= ord(c) <= 0xffef)
    font = TTFont(args.source, fontNumber=2)
    if font["name"].getDebugName(1) != "Noto Sans CJK SC":
        raise ValueError("Expected Noto Sans CJK SC at face 2")
    options = subset.Options()
    options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14, 16, 17]
    options.name_languages = ["*"]
    options.hinting = False
    sub = subset.Subsetter(options)
    sub.populate(unicodes=[ord(c) for c in chars])
    sub.subset(font)
    names = {
        1: "Cellar Han UI", 2: "Regular", 3: "CellarHanUI-Regular-2.004",
        4: "Cellar Han UI Regular", 6: "CellarHanUI-Regular",
        16: "Cellar Han UI", 17: "Regular",
    }
    for record in font["name"].names:
        if record.nameID in names:
            record.string = names[record.nameID].encode(
                record.getEncoding(), errors="replace"
            )
    cff = font["CFF "].cff
    cff.fontNames[0] = "CellarHanUI-Regular"
    top = cff.topDictIndex[0]
    top.FullName = "Cellar Han UI Regular"
    top.FamilyName = "Cellar Han UI"
    missing = {ord(c) for c in chars} - set(font.getBestCmap())
    if missing:
        raise ValueError("Source font lacks " + str(sorted(missing)))
    font.save(root / "app/assets/fonts/CellarHanUI-Regular.otf")


if __name__ == "__main__":
    main()
