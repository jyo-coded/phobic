"""Cuts the letters of the terminal's eye out of the desktop eye's code font (Recursive, SIL Open Font License 1.1, no
reserved font name; the licence is packages/eye/fonts/OFL.txt): the visible ASCII characters in two weights, as plain
TrueType. They are drawn 5 to 10 points tall.  usage: python letters.py      (needs fonttools and brotli)"""
import io
import pathlib

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

here = pathlib.Path(__file__).resolve().parent
for weight in (400, 700):
    font = TTFont(here.parents[2] / "packages/eye/fonts/Recursive-code.woff2")
    font.flavor = None
    font = instancer.instantiateVariableFont(font, {"wght": weight}, updateFontNames=False)
    o = subset.Options()
    o.layout_features, o.name_IDs, o.hinting, o.notdef_outline = [], [0, 1, 2, 13, 14], False, True
    o.drop_tables += ["GSUB", "GPOS", "GDEF", "STAT", "DSIG", "gasp", "MVAR", "HVAR", "avar"]
    cut = subset.Subsetter(o)
    cut.populate(unicodes=range(0x21, 0x7F))
    cut.subset(font)
    out = here / f"letters-{weight}.ttf"
    font.save(out)
    print(out.name, out.stat().st_size, "bytes")
