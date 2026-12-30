"""Rebuild private Wiki faces from the bundled OFL font with fonttools 4.69.1."""
from pathlib import Path
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools import subset

root = Path(__file__).resolve().parents[1] / "Brand/fonts"
family = "Sema Wiki"
for style, weight in (("Regular", 400), ("Bold", 700), ("Thin", 100)):
    source = TTFont(root / "GolosText.ttf", recalcTimestamp=False)
    font = instantiateVariableFont(source, {"wght": max(400, weight)})
    if weight == 100:
        # A separate face keeps the original character indices in CoreText.
        # Limit the alphabet to Markdown delimiters.
        cut = subset.Subsetter()
        cut.populate(text="m*_`~#>=[]| ")
        cut.subset(font)
        for name in font.getGlyphOrder():
            font["hmtx"][name] = (0, 0)
            font["glyf"][name] = TTGlyphPen(None).glyph()
        for table in ("GSUB","GPOS","GDEF","kern"):
            if table in font:
                del font[table]
    if "STAT" in font:
        del font["STAT"]
    names = font["name"]
    ps = family.replace(" ", "") + "-" + style
    names.names = [n for n in names.names if n.nameID not in {1,2,3,4,6,16,17,25}]
    for key, name in {1:family,2:style,3:ps+";1.0",4:family+" "+style,6:ps,16:family,17:style}.items():
        names.setName(name,key,3,1,0x409)
    font["OS/2"].usWeightClass = weight
    font["OS/2"].fsSelection = (font["OS/2"].fsSelection & ~97) | (32 if weight == 700 else 64 if weight == 400 else 0)
    font["head"].macStyle = 1 if weight == 700 else 0
    font.save(root / (ps + ".ttf"))
