"""Maakt proefsoorten.pdf: drie regels in de meegeleverde Serif.otf (assets/fonts/standard), als
kale CFF, als Type 1 en als Type 3, met alleen de letters die erin staan.
Gebruik: python3 maak-proefsoorten.py uit.pdf   (vraagt fontTools)"""
import io, os, sys
from fontTools import subset
from fontTools.misc.eexec import encrypt
from fontTools.pens.basePen import BasePen
from fontTools.ttLib import TTFont

OTF = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../../../assets/fonts/standard/Serif.otf")
TEXT = "Bedankt voor uw boeking"
font = TTFont(OTF)
options = subset.Options(); options.notdef_outline = True; options.desubroutinize = True
cutter = subset.Subsetter(options); cutter.populate(text=TEXT); cutter.subset(font)
cmap, glyphs, upem = font.getBestCmap(), font.getGlyphSet(), font["head"].unitsPerEm
cff = font.getTableData("CFF ")
chars = sorted(set(TEXT)); first, last = ord(chars[0]), ord(chars[-1])
width = lambda ch: round(font["hmtx"][cmap[ord(ch)]][0] * 1000 / upem)
widths = " ".join(str(width(chr(c))) if chr(c) in chars else "0" for c in range(first, last + 1))


class Ops(BasePen):
    def __init__(self, g): super().__init__(g); self.out = []
    def _moveTo(self, p): self.out.append("%g %g m" % p)
    def _lineTo(self, p): self.out.append("%g %g l" % p)
    def _curveToOne(self, a, b, c): self.out.append("%g %g %g %g %g %g c" % (*a, *b, *c))
    def _closePath(self): self.out.append("h")


def drawing(ch):
    pen = Ops(glyphs); glyphs[cmap[ord(ch)]].draw(pen)
    w = font["hmtx"][cmap[ord(ch)]][0]
    return ("%d 0 0 -300 %d 1000 d1\n" % (w, upem) + "\n".join(pen.out) + "\nf\n").encode()


def number(v):
    v = round(v)
    if -107 <= v <= 107: return bytes([v + 139])
    if 108 <= v <= 1131: return bytes([(v - 108 >> 8) + 247, v - 108 & 255])
    if -1131 <= v <= -108: return bytes([(-v - 108 >> 8) + 251, -v - 108 & 255])
    return b"\xff" + v.to_bytes(4, "big", signed=True)


class Type1(BasePen):
    """De tekening als Type 1: elke stap vanaf het vorige punt, in hele eenheden."""
    def __init__(self, g, w): super().__init__(g); self.at = (0, 0); self.out = number(0) + number(w) + b"\x0d"
    def step(self, op, *points):
        for p in points:
            p = (round(p[0]), round(p[1])); self.out += number(p[0] - self.at[0]) + number(p[1] - self.at[1]); self.at = p
        self.out += op
    def _moveTo(self, p): self.step(b"\x15", p)
    def _lineTo(self, p): self.step(b"\x05", p)
    def _curveToOne(self, a, b, c): self.step(b"\x08", a, b, c)
    def _closePath(self): self.out += b"\x09"


def type1():
    shapes = b""
    for ch in chars:
        pen = Type1(glyphs, font["hmtx"][cmap[ord(ch)]][0]); glyphs[cmap[ord(ch)]].draw(pen)
        code = encrypt(b"\0" * 4 + pen.out + b"\x0e", 4330)[0]
        shapes += b"/%s %d RD " % (cmap[ord(ch)].encode(), len(code)) + code + b" ND\n"
    empty = encrypt(b"\0" * 4 + number(0) + number(500) + b"\x0d\x0e", 4330)[0]
    shapes += b"/.notdef %d RD " % len(empty) + empty + b" ND\n"
    clear = (b"%%!PS-AdobeFont-1.0: ProefSerif\n11 dict begin\n/FontInfo 1 dict dup begin /isFixedPitch false def end readonly def\n/FontName /ProefSerif def\n/PaintType 0 def\n/FontType 1 def\n"
             b"/FontMatrix [%f 0 0 %f 0 0] readonly def\n/Encoding StandardEncoding def\n/FontBBox {-200 -300 1100 1000} readonly def\ncurrentdict end\ncurrentfile eexec\n" % (1 / upem, 1 / upem))
    private = (b"dup /Private 8 dict dup begin\n/RD {string currentfile exch readstring pop} executeonly def\n/ND {noaccess def} executeonly def\n/NP {noaccess put} executeonly def\n/BlueValues [] def\n/password 5839 def\n"
               b"2 index /CharStrings %d dict dup begin\n" % (len(chars) + 1) + shapes + b"end\nend\nreadonly put\nnoaccess put\ndup /FontName get exch definefont pop\nmark currentfile closefile\n")
    secret, tail = encrypt(b"\0" * 4 + private, 55665)[0], (b"0" * 64 + b"\n") * 8 + b"cleartomark\n"
    return clear + secret + tail, (len(clear), len(secret), len(tail))


def build(path):
    objects = []
    def add(body): objects.append(body if isinstance(body, bytes) else body.encode()); return len(objects)
    def stream(data, extra=""): return add(b"<<%s/Length %d>>stream\n" % (extra.encode(), len(data)) + data + b"\nendstream")
    def simple(name, key, program):
        d = add(f"<</Type/FontDescriptor/FontName/{name}/Flags 34/FontBBox[-200 -300 1100 1000]/ItalicAngle 0/Ascent 750/Descent -250/CapHeight 660/StemV 80/{key} {program} 0 R>>")
        return add(f"<</Type/Font/Subtype/Type1/BaseFont/{name}/FirstChar {first}/LastChar {last}/Widths[{widths}]/Encoding/WinAnsiEncoding/FontDescriptor {d} 0 R>>")
    add("<</Type/Catalog/Pages 2 0 R>>"); add("<</Type/Pages/Kids[3 0 R]/Count 1>>"); add("")
    fonts = {"F1": simple("AAAAAA+ProefSerif", "FontFile3", stream(cff, "/Subtype/Type1C"))}
    data, lengths = type1()
    fonts["F2"] = simple("BAAAAA+ProefSerif", "FontFile", stream(data, "/Length1 %d/Length2 %d/Length3 %d" % lengths))
    procs = " ".join(f"/g{ord(c)} {stream(drawing(c))} 0 R" for c in chars)
    names = " ".join(f"{ord(c)}/g{ord(c)}" for c in chars)
    pairs = "".join("<%02X><%04X>" % (ord(c), ord(c)) for c in chars)
    uni = stream(f"1 begincodespacerange<00><FF>endcodespacerange {len(chars)} beginbfchar {pairs} endbfchar".encode())
    wide = " ".join(str(font["hmtx"][cmap[c]][0]) if chr(c) in chars else "0" for c in range(first, last + 1))
    d = add("<</Type/FontDescriptor/FontName/CAAAAA+ProefSerif/Flags 4/ItalicAngle 0>>")
    fonts["F3"] = add(f"<</Type/Font/Subtype/Type3/FontMatrix[{1 / upem} 0 0 {1 / upem} 0 0]/FontBBox[0 -300 {upem} 1000]/FirstChar {first}/LastChar {last}/Widths[{wide}]/CharProcs<<{procs}>>/Encoding<</Type/Encoding/Differences[{names}]>>/ToUnicode {uni} 0 R/FontDescriptor {d} 0 R>>")
    content = stream("".join(f"BT /{f} 18 Tf 20 {180 - 60 * i} Td ({TEXT}) Tj ET\n" for i, f in enumerate(fonts)).encode())
    objects[2] = f"<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 224.88]/Contents {content} 0 R/Resources<</Font<<{' '.join(f'/{k} {v} 0 R' for k, v in fonts.items())}>>>>>>".encode()
    out, offsets = io.BytesIO(), []
    out.write(b"%PDF-1.5\n")
    for i, body in enumerate(objects, 1): offsets.append(out.tell()); out.write(b"%d 0 obj\n" % i + body + b"\nendobj\n")
    start = out.tell()
    out.write(b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1) + b"".join(b"%010d 00000 n \n" % o for o in offsets))
    out.write(b"trailer<</Size %d/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF\n" % (len(objects) + 1, start))
    open(path, "wb").write(out.getvalue())


build(sys.argv[1])
