#!/usr/bin/env python3
"""Schrijft proefscheef.pdf: een verzonnen scan waarvan de onzichtbare tekst een regel te laag ligt,
zoals sommige scan-apps die achterlaten. Nodig: reportlab, Pillow en pdftoppm."""
import io, pathlib, subprocess, tempfile
from PIL import Image
from reportlab.lib.utils import ImageReader
from reportlab.pdfgen import canvas

LINES = ["Harbour notes for the spring season", "Lantern keepers meet every Monday", "Bring gloves, rope and a whistle",
         "Painted buoys mark the channel", "Herons nest beside the old mill", "Visitors may borrow a small boat",
         "Please return the oars by sunset", "Coffee is served under the awning"]
SIZE, STEP, X, TOP = (420, 300), 30, 40, 250

def text(c, drop):
    for n, line in enumerate(LINES):
        t = c.beginText(X, TOP - n * STEP - drop)
        t.setFont("Helvetica", 15)
        t.setTextRenderMode(3 if drop else 0)
        t.textOut(line)
        c.drawText(t)

here = pathlib.Path(__file__).parent
with tempfile.TemporaryDirectory() as tmp:
    c = canvas.Canvas(f"{tmp}/a.pdf", pagesize=SIZE); text(c, 0); c.save()
    subprocess.run(["pdftoppm", "-r", "200", "-gray", "-singlefile", f"{tmp}/a.pdf", f"{tmp}/a"], check=True)
    jpg = io.BytesIO(); Image.open(f"{tmp}/a.pgm").save(jpg, "JPEG", quality=85); jpg.seek(0)
    c = canvas.Canvas(str(here / "proefscheef.pdf"), pagesize=SIZE, invariant=1)
    c.drawImage(ImageReader(jpg), 0, 0, *SIZE); text(c, STEP); c.save()
