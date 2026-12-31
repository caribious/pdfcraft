#!/usr/bin/env python3
"""Schrijft proefafschrift.pdf: een verzonnen bankafschrift met de eigenaardigheden van een
AFP-printdriver (CrawfordTech e.d.), waar de editor over struikelde. Geen echte gegevens.

    python3 -I maak-proefafschrift.py            (vanuit deze map; heeft Pillow nodig)

Wat het bestand nabootst:
  * alle tekst staat in Type 3-bitmaplettertypes: plaatjes op 300 dpi achter een identiteits-
    /FontMatrix, getoond met `0.24 Tf` (72/300);
  * /Differences en /Widths noemen de hele codepagina, /CharProcs alleen de tekens die op de
    pagina voorkomen (een code zonder plaatje tekent niets);
  * geen /BaseFont en geen /FontDescriptor: vet en familie zitten alleen in de AFP-naam
    (C0A075.. is het vet van C0A055..; C0T.. is de schreefletter, C0D0GT.. de vaste breedte);
  * bedragen staan er twee keer: een witte kopie in het ene lettertype, de zwarte erboven in
    een tweede kopie van dat lettertype;
  * rechts uitlijnen gaat met voorloopspaties, regels eindigen op vaste breedte met spaties.

De letterplaatjes komen uit assets/fonts (standard/Sans.otf, SansBold.otf, Serif.otf en
JetBrainsMono-Regular.ttf; zie ATTRIBUTION.toml).
De uitvoer is byte voor byte herhaalbaar. De posities die afschrift.mjs aanklikt staan onderaan
dit bestand in LAYOUT en worden als proefafschrift.json naast de PDF geschreven.
"""
import json
import os
import zlib

from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "../../../.."))
FONTS = os.path.join(REPO, "assets/fonts")
DPI = 300
TF = 72 / DPI  # 0.24
PAGE = (612, 792)
CODES = range(32, 127)

# Glyph names for /Differences: the whole printable range, as the driver lists the code page.
NAMES = {
    32: "space", 33: "exclam", 34: "quotedbl", 35: "numbersign", 36: "dollar", 37: "percent", 38: "ampersand",
    39: "quotesingle", 40: "parenleft", 41: "parenright", 42: "asterisk", 43: "plus", 44: "comma", 45: "hyphen",
    46: "period", 47: "slash", 48: "zero", 49: "one", 50: "two", 51: "three", 52: "four", 53: "five", 54: "six",
    55: "seven", 56: "eight", 57: "nine", 58: "colon", 59: "semicolon", 60: "less", 61: "equal", 62: "greater",
    63: "question", 64: "at", 91: "bracketleft", 92: "backslash", 93: "bracketright", 94: "asciicircum",
    95: "underscore", 96: "grave", 123: "braceleft", 124: "bar", 125: "braceright", 126: "asciitilde",
}
for c in list(range(65, 91)) + list(range(97, 123)):
    NAMES[c] = chr(c)


class Bitmap:
    """One bitmap font: a face at a point size, with glyphs for `used` only."""

    def __init__(self, name, face, points):
        self.name, self.points = name, points
        self.px = round(points * DPI / 72)
        self.font = ImageFont.truetype(os.path.join(FONTS, face), self.px)
        self.used = set()

    def advance(self, ch):
        return round(self.font.getlength(ch))

    def width(self, text):
        """In points, as shown at TF."""
        return sum(self.advance(c) for c in text) * TF

    def glyph(self, ch):
        """(advance, box, content stream) of one character, in pixels."""
        adv = self.advance(ch)
        box = self.font.getbbox(ch)  # left, top, right, bottom; y down from the ascender line
        ascent, _ = self.font.getmetrics()
        if ch == " " or box[2] <= box[0] or box[3] <= box[1]:
            return adv, (0, 0, 0, 0), f"{adv} 0 0 0 0 0 d1".encode()
        w, h = box[2] - box[0], box[3] - box[1]
        img = Image.new("L", (w, h), 255)
        ImageDraw.Draw(img).text((-box[0], -box[1]), ch, font=self.font, fill=0)
        bits = img.point(lambda v: 255 if v > 127 else 0).convert("1").tobytes()  # bit 0 = ink
        llx, lly = box[0], ascent - box[3]
        urx, ury = llx + w, lly + h
        stream = (
            f"{adv} 0 {llx} {lly} {urx} {ury} d1\nq {w} 0 0 {h} {llx} {lly} cm\n"
            f"BI /W {w} /H {h} /IM true /BPC 1 /F /AHx ID\n{bits.hex().upper()}>\nEI Q"
        ).encode()
        return adv, (llx, lly, urx, ury), stream


class Pdf:
    def __init__(self):
        self.objects = []

    def add(self, body):
        self.objects.append(body if isinstance(body, bytes) else body.encode())
        return len(self.objects)

    def stream(self, data, extra=""):
        packed = zlib.compress(data, 9)
        return self.add(f"<< /Length {len(packed)} /Filter /FlateDecode {extra}>>\nstream\n".encode() + packed + b"\nendstream")

    def write(self, path, root):
        out = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
        offsets = []
        for i, body in enumerate(self.objects, 1):
            offsets.append(len(out))
            out += f"{i} 0 obj\n".encode() + body + b"\nendobj\n"
        xref = len(out)
        out += f"xref\n0 {len(self.objects) + 1}\n0000000000 65535 f \n".encode()
        out += b"".join(f"{o:010d} 00000 n \n".encode() for o in offsets)
        out += f"trailer\n<< /Size {len(self.objects) + 1} /Root {root} 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
        with open(path, "wb") as f:
            f.write(out)


def main():
    regular = Bitmap("C0A05500_14", "standard/Sans.otf", 10)
    regular2 = Bitmap("C0A05500_15", "standard/Sans.otf", 10)  # the second copy the black amounts use
    small = Bitmap("C0A05580_18", "standard/Sans.otf", 8)
    bold = Bitmap("C0A07500_21", "standard/SansBold.otf", 10)
    bold_small = Bitmap("C0A07580_19", "standard/SansBold.otf", 8)
    serif = Bitmap("C0T05580_22", "standard/Serif.otf", 8)
    mono = Bitmap("C0D0GT10_13", "JetBrainsMono-Regular.ttf", 6)

    ops, layout = [], {}

    def show(key, font, text, x, y, color="0 g"):
        font.used.update(text)
        raw = text.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")
        ops.append(f"BT {color} /{font.name} {TF:.2f} Tf {x:.2f} {y:.2f} Td ({raw}) Tj ET")
        if key:
            # Where the visible words are, in points from the page's top left (what the test clicks).
            lead = len(text) - len(text.lstrip(" "))
            x0 = x + font.width(text[:lead])
            x1 = x0 + font.width(text.strip(" "))
            layout[key] = {"text": text, "at": [round((x0 + x1) / 2, 1), round(PAGE[1] - y - font.points * 0.3, 1)], "x": [round(x0, 1), round(x1, 1)], "left": round(x, 1)}

    def right(key, font, text, edge, y, pad=40, **kw):
        """Right-aligned the driver's way: leading blanks up to a fixed number of characters."""
        text = text.rjust(pad)
        show(key, font, text, edge - font.width(text), y, **kw)

    def left(key, font, text, x, y, pad=40):
        show(key, font, text.ljust(pad), x, y)

    # The bank, top right; the customer, left: fixed-width rows padded with blanks.
    right("bank", regular, "Northwind Bank N.V.", 583, 742)
    right("road", regular, "Harbour Road 15", 583, 730)
    right("contact", small, "How to Contact us:", 583, 684, pad=18)
    right("tel", regular, "Tel.No. (+000) 5550100", 583, 660)
    left("name", regular, "CONTOSO TRADING BV", 83, 640)
    left("street", regular, "KAYA EXAMPLE 49", 83, 628)
    left("city", regular, "SPRINGFIELD", 83, 616)
    left("island", regular, "LAKELAND, EAST AND WEST ISLAND", 83, 604)
    right("account", regular, "Day to Day Business Account", 583, 604)
    # A notice in the serif face, and the job line in the fixed-pitch one.
    # It ends where the island row's trailing blanks do, which is no edge to be aligned to: retyped
    # shorter it must stay at its left edge (afschrift.mjs checks).
    show("notice", serif, "Please notify the Bank in writing of any errors within 30 days.", 97, 568)
    show("job", mono, "JOB1 HRI 0014-31-000 000097", 58, 422)  # in view without scrolling: the test clicks it
    # The summary: a bold heading in two pieces, labels in the small face, amounts drawn twice.
    show("summary1", bold_small, "STATEMENT ", 280, 532)
    show("summary2", bold_small, "SUMMARY", 280 + bold_small.width("STATEMENT "), 532)
    ops.append("0.5 w 55 524 502 -84 re S 55 500 m 557 500 l S 306 524 m 306 440 l S")
    # The amounts end where the blanks of the transaction's description do (below): an edge of
    # ink at the spot where a padded row has none, as on the statement this is made after.
    description = "   Merchant Deposit Credit".ljust(40)
    edge = 126 + regular.width(description)
    rows = [("opening", "Opening Balance", "47,916.30", 508), ("debits", "Debits", "-385,204.17", 484), ("credits", "Credits", "362,740.58", 464)]
    for key, label, amount, y in rows:
        show("label_" + key, small, " " + label, 55, y)
        padded = amount.rjust(20)
        x = edge - regular.width(padded)
        show(None, regular, padded, x, y, color="1 1 1 rg")  # the white copy underneath
        show(key, regular2, padded, x, y)  # the black one on top, in the font's second copy
    # The transactions: a bold heading and two rows.
    show("detail", bold, "TRANSACTION DETAIL", 58, 400)
    ops.append("1 w 55 394 m 557 394 l S")
    # A transaction as the driver writes it: each cell a row of its own, the description indented
    # with blanks and padded with them to forty characters, one row under the other.
    show("date", regular, "2005", 61, 376)
    show(None, regular, "2005", 97, 376)
    show("desc", regular, description, 126, 376)
    show("ref", regular, "   480216      -Credit Card Settlement".ljust(40), 126, 364)
    right("credit", regular2, "18,926.35 CR", 471, 376, pad=21)

    pdf = Pdf()
    fonts = {}
    for font in (regular, regular2, small, bold, bold_small, serif, mono):
        procs, box = {}, [0, 0, 0, 0]
        for ch in sorted(font.used | {" "}):
            _, b, stream = font.glyph(ch)
            box = [min(box[0], b[0]), min(box[1], b[1]), max(box[2], b[2]), max(box[3], b[3])]
            procs[NAMES[ord(ch)]] = pdf.stream(stream)
        # Every code has a name and a width; only the characters on the page have a glyph.
        widths = " ".join(str(font.advance(chr(c))) for c in CODES)
        differences = " ".join("/" + NAMES[c] for c in CODES)
        charprocs = " ".join(f"/{n} {o} 0 R" for n, o in sorted(procs.items()))
        fonts[font.name] = pdf.add(
            f"<< /Type /Font /Subtype /Type3 /Name /{font.name} /FontMatrix [1 0 0 1 0 0] "
            f"/FontBBox [{box[0]} {box[1]} {box[2]} {box[3]}] /FirstChar 32 /LastChar 126 /Widths [{widths}] "
            f"/Encoding << /Type /Encoding /Differences [32 {differences}] >> /CharProcs << {charprocs} >> /Resources << /ProcSet [/PDF /ImageB] >> >>"
        )
    content = pdf.stream("\n".join(ops).encode())
    resources = " ".join(f"/{n} {o} 0 R" for n, o in fonts.items())
    pages = len(pdf.objects) + 2
    page = pdf.add(f"<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 {PAGE[0]} {PAGE[1]}] /Contents {content} 0 R /Resources << /Font << {resources} >> >> >>")
    assert pdf.add(f"<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>") == pages
    root = pdf.add(f"<< /Type /Catalog /Pages {pages} 0 R >>")
    pdf.write(os.path.join(HERE, "proefafschrift.pdf"), root)
    with open(os.path.join(HERE, "proefafschrift.json"), "w") as f:
        json.dump({"page": PAGE, "rows": layout}, f, indent=1, sort_keys=True)
        f.write("\n")


if __name__ == "__main__":
    main()
