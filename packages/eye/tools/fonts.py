"""Cuts the two fonts of the package out of the official Recursive (SIL Open Font License 1.1, no reserved font name):
one between sans and mono for text, one mono for code. Only the weights and the Latin characters that are used stay.

The source is ofl/recursive/Recursive[CASL,CRSV,MONO,slnt,wght].ttf of https://github.com/google/fonts.
usage: python fonts.py <that file> ../fonts      (needs fonttools and brotli)"""
import io
import pathlib
import sys

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

src, out = sys.argv[1], pathlib.Path(sys.argv[2])
keep = [*range(0x20, 0x7F), *range(0xA0, 0x180), 0x192, 0x218, 0x219, 0x21A, 0x21B, 0x2C6, 0x2C7, *range(0x2D8, 0x2DE), 0x3BC, 0x3C0, *range(0x2010, 0x2028), *range(0x202F, 0x2040), 0x2044, *range(0x2070, 0x2095), *range(0x20A0, 0x20C0), 0x2116, 0x2122, *range(0x2190, 0x219A), 0x21B5, *range(0x2200, 0x2266), 0x25A0, 0x25B2, 0x25B6, 0x25CF, 0x25CB, 0x2713, 0x2717]
for name, mono in [("text", 0.5), ("code", 1.0)]:
    font = instancer.instantiateVariableFont(TTFont(src), {"MONO": mono, "CASL": 0, "CRSV": 0, "slnt": 0, "wght": (400, 700)}, updateFontNames=False)
    whole = io.BytesIO()
    font.save(whole)
    whole.seek(0)
    font, o = TTFont(whole), subset.Options()
    o.flavor, o.layout_features, o.name_IDs, o.notdef_outline, o.hinting = "woff2", ["ccmp", "locl", "mark", "mkmk", "kern", "case"], ["*"], True, False
    o.drop_tables += ["DSIG"]
    cut = subset.Subsetter(o)
    cut.populate(unicodes=keep)
    cut.subset(font)
    subset.save_font(font, str(out / f"Recursive-{name}.woff2"), o)
    print(name, (out / f"Recursive-{name}.woff2").stat().st_size)
