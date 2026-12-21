#!/usr/bin/env python3
"""Wraps the renderer's bundled standard-font faces (bare CFF programs, from hayro-interpret's assets) in
OpenType files the interface can load: the outlines are unchanged; the character map comes from the
glyph names and the advances from the charstrings. Needs fontTools.

    python3 build.py <hayro-interpret>/assets
"""
import io, sys
from pathlib import Path
from fontTools import agl
from fontTools.cffLib import CFFFontSet
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.boundsPen import BoundsPen
from fontTools.ttLib import TTFont, newTable
from fontTools.ttLib.tables.DefaultTable import DefaultTable

FACES = ["Sans", "SansBold", "SansItalic", "SansBoldItalic", "Serif", "SerifBold", "SerifItalic", "SerifBoldItalic"]
src, out = Path(sys.argv[1]), Path(__file__).parent
for face in FACES:
    cff = CFFFontSet()
    program = (src / f"Foxit{face}.pfb").read_bytes()
    cff.decompile(io.BytesIO(program), None)
    top = cff[0]
    strings, order = top.CharStrings, top.charset
    metrics, bounds, cmap = {}, [], {}
    for name in order:
        pen = BoundsPen(strings)
        strings[name].draw(pen)
        metrics[name] = (round(strings[name].width), round(pen.bounds[0]) if pen.bounds else 0)
        if pen.bounds:
            bounds.append(pen.bounds)
        text = agl.toUnicode(name)
        if len(text) == 1:
            cmap.setdefault(ord(text), name)
    cmap.setdefault(0xA0, cmap.get(0x20, order[0]))
    fb = FontBuilder(1000, isTTF=False)
    fb.setupGlyphOrder(list(order))
    fb.setupCharacterMap(cmap)
    table = newTable("CFF ")
    table.cff = cff
    fb.font["CFF "] = table
    fb.setupMaxp()
    fb.setupHorizontalMetrics(metrics)
    top_y, low_y = round(max(b[3] for b in bounds)), round(min(b[1] for b in bounds))
    fb.setupHorizontalHeader(ascent=900, descent=-250)
    bold, italic = "Bold" in face, "Italic" in face
    fb.setupNameTable({"familyName": "PdfCraft Standard " + ("Serif" if "Serif" in face else "Sans"),
                       "styleName": (("Bold " if bold else "") + ("Italic" if italic else "")).strip() or "Regular"})
    fb.setupOS2(sTypoAscender=900, sTypoDescender=-250, usWinAscent=max(900, top_y), usWinDescent=max(250, -low_y), usWeightClass=700 if bold else 400)
    fb.setupPost()
    # The same bytes on every run.
    fb.font["head"].created = fb.font["head"].modified = 0xC0000000
    fb.font.recalcTimestamp = False
    built = io.BytesIO()
    fb.save(built)
    # The program's own bytes, not the recompiled copy.
    font = TTFont(io.BytesIO(built.getvalue()), recalcTimestamp=False, recalcBBoxes=False)
    font.sfntVersion = "OTTO"
    font["CFF "] = DefaultTable("CFF ")
    font["CFF "].data = program
    font.save(out / f"{face}.otf")
    print(face, len(order), "glyphs", (out / f"{face}.otf").stat().st_size, "bytes")
