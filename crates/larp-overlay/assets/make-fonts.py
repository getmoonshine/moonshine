"""Rebuild the overlay fonts from the launcher's Host Grotesk. Requires fonttools[woff] (tested with 4.66.0)."""

from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont, newTable
from fontTools.ttLib.reorderGlyphs import reorderGlyphs
from fontTools.ttLib.tables._k_e_r_n import KernTable_format_0
from fontTools.varLib.instancer import instantiateVariableFont

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parents[2] / "launcher/src/fonts"
FONT = "host-grotesk-latin.woff2"
FACES = [
    ("Regular", FONT, {"wght": 450}),
    ("SemiBold", FONT, {"wght": 580}),
    ("Bold", FONT, {"wght": 700}),
    ("Heading", FONT, {"wght": 640}),
    ("Unit", FONT, {"wght": 550}),
    ("Display", FONT, {"wght": 680}),
]
CHARS = [*range(32, 127), *range(160, 256), *map(ord, "…‘’“”–↑↓−")]


def lookups(font, table, feature):
    layout = font[table].table
    record = next(item for item in layout.FeatureList.FeatureRecord if item.FeatureTag == feature)
    return [layout.LookupList.Lookup[index] for index in record.Feature.LookupListIndex]


def tabular_digits(font):
    # The font's own digits already share one width.
    assert len({font["hmtx"][font.getBestCmap()[d]][0] for d in range(ord("0"), ord("9") + 1)}) == 1


def legacy_kern(font):
    # Explicit pairs (even zeroes) take precedence over the class pairs after them.
    pairs = {}
    glyphs = list(dict.fromkeys(font.getBestCmap().values()))
    for lookup in lookups(font, "GPOS", "kern"):
        for table in lookup.SubTable:
            if table.LookupType == 9:
                table = table.ExtSubTable
            if table.LookupType != 2:
                continue
            for i, left in enumerate(table.Coverage.glyphs):
                if table.Format == 1:
                    for pair in table.PairSet[i].PairValueRecord:
                        value = pair.Value1
                        pairs.setdefault((left, pair.SecondGlyph), getattr(value, "XAdvance", 0) or 0)
                else:
                    row = table.Class1Record[table.ClassDef1.classDefs.get(left, 0)]
                    for right in glyphs:
                        value = row.Class2Record[table.ClassDef2.classDefs.get(right, 0)].Value1
                        pairs.setdefault((left, right), getattr(value, "XAdvance", 0) or 0)
    kern = KernTable_format_0()
    kern.version = 0
    kern.coverage = 1
    # The table's length has 16 bits: ASCII pairs that move by more than a hair.
    ascii_glyphs = {g for c, g in font.getBestCmap().items() if c < 127}
    kern.kernTable = {pair: amount for pair, amount in pairs.items() if abs(amount) >= 4 and set(pair) <= ascii_glyphs}
    assert len(kern.kernTable) < 10900
    font["kern"] = newTable("kern")
    font["kern"].version = 0
    font["kern"].kernTables = [kern]


def make_face(face, source, axes):
    font = TTFont(SOURCE / source, recalcTimestamp=False)
    font.flavor = None
    instantiateVariableFont(font, axes, inplace=True)
    tabular_digits(font)
    options = subset.Options(hinting=False, layout_features=["kern"], name_IDs=[0, 13, 14])
    options.drop_tables += ["STAT", "gasp"]
    keep = subset.Subsetter(options=options)
    keep.populate(unicodes=CHARS)
    keep.subset(font)
    legacy_kern(font)
    for tag in ("GPOS", "GDEF", "GSUB"):
        if tag in font:
            del font[tag]

    # Give each static instance its own name instead of the variable font's default.
    family = f"Overlay {face}"
    for key, value in [(1, family), (2, "Regular"), (4, family), (6, f"Overlay-{face}")]:
        font["name"].setName(value, key, 3, 1, 0x409)
    # Consecutive glyph IDs let the cmap encode whole ranges at once.
    order = [".notdef", *font.getBestCmap().values(), *font.getGlyphOrder()]
    reorderGlyphs(font, list(dict.fromkeys(order)))
    assert font["head"].unitsPerEm == 1000 and font["OS/2"].sCapHeight == 700
    font.save(HERE / f"{face}.ttf")


if __name__ == "__main__":
    lines = (SOURCE / "OFL.txt").read_text(encoding="utf-8").splitlines()
    (HERE / "OFL.txt").write_text("".join(line.rstrip() + "\n" for line in lines), encoding="utf-8", newline="\n")
    for face in FACES:
        make_face(*face)
