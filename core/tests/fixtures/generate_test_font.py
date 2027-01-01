#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Generate a tiny, original TrueType font for real-Wine GDI tests (fonttools)."""
import sys
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

if len(sys.argv) != 2:
    sys.exit("Usage: generate_test_font.py /absolute/fixture.ttf")

glyphs = {}
for name in (".notdef", "space", "A"):
    pen = TTGlyphPen(None)
    if name == "A":
        for point in ((100, 0), (500, 0), (300, 700)):
            if point == (100, 0):
                pen.moveTo(point)
            else:
                pen.lineTo(point)
        pen.closePath()
    glyphs[name] = pen.glyph()

font = FontBuilder(1000, isTTF=True)
font.setupGlyphOrder(list(glyphs))
font.setupCharacterMap({32: "space", 65: "A"})
font.setupGlyf(glyphs)
font.setupHorizontalMetrics({name: (600, 0) for name in glyphs})
font.setupHorizontalHeader(ascent=800, descent=-200)
font.setupNameTable({"familyName": "Cellar Fixture Font", "styleName": "Regular", "uniqueFontIdentifier": "CellarFixtureFont-Regular", "fullName": "Cellar Fixture Font Regular", "psName": "CellarFixtureFont-Regular"})
font.setupOS2(sTypoAscender=800,sTypoDescender=-200,usWinAscent=800,usWinDescent=200)
font.setupPost()
font.save(sys.argv[1])
