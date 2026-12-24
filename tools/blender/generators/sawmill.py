"""Steam sawmill, about 1870: a long open-sided mill shed on timber posts with the
saw floor raised, a log slide up from the log yard at one end, a boiler house with a
tall iron stack behind, a sawdust heap and stacks of sawn lumber in front.

The front (the lumber yard and loading side) faces +Y. Origin at ground level in the
middle of the whole footprint (log slide and sawdust heap included). `log_deck` is the foot of the log slide, where logs arrive;
`lumber` is the middle of the lumber stacks.
"""

import math

from logistically_blender import Part, empty
from logistically_build import gable_roof, recentre, shed_roof, walls

KEY = "sawmill"
CLASS = "Building"

HX, HY = 10.0, 4.0
FLOOR = 1.2
EAVE = 5.0
RIDGE = 7.2


def build(coll, M):
    b = Part("building")
    timber, wood, iron = M["timber"], M["weathered"], M["iron"]
    # Saw floor on posts; posts carrying the roof; low half walls.
    b.block(M["plank_light"], -HX, HX, -HY, HY, FLOOR - 0.15, FLOOR)
    for k in range(6):
        x = -HX + 0.15 + k * (2 * HX - 0.3) / 5
        for y in (-HY + 0.15, HY - 0.15):
            b.block(timber, x - 0.15, x + 0.15, y - 0.15, y + 0.15, 0.0, EAVE)
        b.block(timber, x - 0.12, x + 0.12, -HY, HY, FLOOR - 0.45, FLOOR - 0.15)
    for y in (-HY + 0.05, HY - 0.05):
        b.block(wood, -HX, HX, y - 0.05, y + 0.05, FLOOR, FLOOR + 1.0)
        b.block(timber, -HX, HX, y - 0.12, y + 0.12, EAVE - 0.3, EAVE)
    walls(b, wood, -HX, -HX + 0.1, -HY, HY, EAVE, EAVE, RIDGE, "X")
    walls(b, wood, HX - 0.1, HX, -HY, HY, EAVE, EAVE, RIDGE, "X")
    gable_roof(b, M["shingle"], "X", -HX - 0.4, HX + 0.4, -HY, HY, EAVE, RIDGE, overhang=0.5)
    # Saw carriage track, a log on the carriage and the circular saw.
    b.block(iron, -HX + 1.0, HX - 3.0, -0.6, 0.6, FLOOR, FLOOR + 0.1)
    b.block(timber, -3.0, 1.0, -0.7, 0.7, FLOOR + 0.1, FLOOR + 0.4)
    b.cylinder(M["wood"], "X", (-1.0, 0.0, FLOOR + 0.8), 0.4, 5.0, 10)
    b.cylinder(M["steel"], "Y", (2.0, 0.85, FLOOR + 0.8), 0.7, 0.03, 16)
    b.block(timber, 1.4, 2.6, 0.95, 1.6, FLOOR, FLOOR + 0.7)

    # Log slide from the yard up to the saw floor, with logs waiting at its foot.
    b.loft(timber, [[(-HX - 7.0, -1.0, 0.0), (-HX - 7.0, 1.0, 0.0), (-HX - 7.0, 1.0, 0.15), (-HX - 7.0, -1.0, 0.15)],
                    [(-HX, -1.0, FLOOR - 0.3), (-HX, 1.0, FLOOR - 0.3), (-HX, 1.0, FLOOR), (-HX, -1.0, FLOOR)]])
    for y in (-0.7, 0.7):
        b.beam(iron, (-HX - 7.0, y, 0.17), (-HX, y, FLOOR + 0.02), 0.06)
    for k, (x, y) in enumerate(((-HX - 8.0, -2.5), (-HX - 8.0, -1.6), (-HX - 8.0, 1.8), (-HX - 8.4, 2.7),
                                (-HX - 8.2, -2.05))):
        z = 0.35 if k < 4 else 0.95
        b.cylinder(M["wood"], "X", (x - 1.0 + 0.3 * k, y, z), 0.35, 5.0, 8)

    # Boiler house behind, with the stack.
    bx0, bx1, by0, by1 = 2.0, 7.0, -9.0, -HY
    walls(b, M["brick"], bx0, bx1, by0, by1, 0.0, 3.6, None)
    shed_roof(b, M["roof_tin"], bx0 - 0.3, bx1 + 0.3, by0 - 0.3, by1, 4.4, 3.5, low_side="-Y")
    b.block(M["doorway"], 3.5, 5.0, by0 - 0.04, by0, 0.0, 2.4)
    b.cylinder(M["sheet_iron"], "Z", (4.5, -6.5, 9.0), 0.45, 14.0, 10)
    b.lathe(M["sheet_iron"], "Z", (4.5, -6.5, 0.0), [(0.45, 15.8), (0.7, 16.0), (0.0, 16.05)], 10)
    for k in range(3):
        a = 2 * math.pi * k / 3 + 0.4
        b.beam(iron, (4.5, -6.5, 14.0), (4.5 + 5.0 * math.cos(a), -6.5 + 5.0 * math.sin(a), 0.0), 0.02)
    # Sawdust heap off the far end, and the lumber stacks in front.
    b.lathe(M["sawdust"], "Z", (HX + 3.0, -2.0, 0.0), [(0.0, 0.0), (3.0, 0.0), (0.4, 2.4), (0.0, 2.5)], 12)
    for x in (-7.0, -2.5, 2.0, 6.5):
        for k in range(3):
            b.block(timber, x - 1.7, x + 1.7, HY + 2.0 + 0.6 * k, HY + 2.15 + 0.6 * k, 0.0, 0.15)
        b.block(M["plank_light"], x - 1.6, x + 1.6, HY + 1.9, HY + 3.4, 0.15, 1.6 + 0.2 * (k % 2))
        for z in (0.55, 1.05):
            b.block(timber, x - 1.65, x + 1.65, HY + 1.85, HY + 3.45, z, z + 0.06)
    obj = b.finish(coll)
    dx, dy = recentre(obj)
    empty("log_deck", (-HX - 7.0 - dx, -dy, 0.0), coll, parent=obj, size=0.8)
    empty("lumber", (-dx, HY + 2.65 - dy, 0.0), coll, parent=obj, size=0.8)
