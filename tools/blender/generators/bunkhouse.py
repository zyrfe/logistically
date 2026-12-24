"""Bunkhouse for single workmen, about 1870: a long one-storey board-and-batten
building in railway red, a door in the middle of each long side under a little hood, a
row of small windows, two stove pipes and a wash bench.

The front faces +Y. Origin at ground level in the middle of the footprint. `door` is
the front door at floor level.
"""

from logistically_blender import Part, empty
from logistically_build import battens, door, gable_roof, shed_roof, steps, stovepipe, walls, window

KEY = "bunkhouse"
CLASS = "Building"

HX, HY = 8.0, 3.2
FLOOR = 0.5
EAVE = 3.2
RIDGE = 5.0


def build(coll, M):
    b = Part("building")
    wall, trim = M["freight_red"], M["window_frame"]
    b.block(M["timber"], -HX - 0.05, HX + 0.05, -HY - 0.05, HY + 0.05, 0.0, FLOOR)
    walls(b, wall, -HX, HX, -HY, HY, FLOOR, EAVE, RIDGE, "X")
    for face, y in (("+Y", HY), ("-Y", -HY)):
        battens(b, M["trim_brown"], face, y, -HX, HX, FLOOR, EAVE, spacing=0.6)
    for face, x in (("+X", HX), ("-X", -HX)):
        battens(b, M["trim_brown"], face, x, -HY, HY, FLOOR, EAVE, spacing=0.6)
        window(b, M, face, x, 0.0, EAVE + 0.2, w=0.6, h=0.6, muntins=False)
    gable_roof(b, M["tarpaper"], "X", -HX - 0.3, HX + 0.3, -HY, HY, EAVE, RIDGE, overhang=0.35)

    for face, y, s in (("+Y", HY, 1), ("-Y", -HY, -1)):
        door(b, M, face, y, 0.0, FLOOR, w=1.0, h=2.1, mat="trim_brown")
        for x in (-6.4, -4.2, -2.0, 2.0, 4.2, 6.4):
            window(b, M, face, y, x, FLOOR + 0.9, w=0.7, h=0.95, muntins=False)
        shed_roof(b, M["tarpaper"], -0.9, 0.9, *sorted((y, y + s * 1.0)), 2.95, 2.75, low_side=face)
        b.block(M["plank_light"], -0.9, 0.9, *sorted((y, y + s * 1.0)), FLOOR - 0.1, FLOOR)
        steps(b, M["plank_light"], -0.7, 0.7, y + s * 1.0, FLOOR, face)
    # Wash bench and basin beside the front door.
    b.block(M["timber"], 1.2, 3.0, HY + 0.1, HY + 0.5, 0.0, 0.8)
    b.cylinder(M["sheet_iron"], "Z", (1.7, HY + 0.3, 0.88), 0.18, 0.16, 10)
    stovepipe(b, M, -4.0, 0.6, RIDGE - 0.6, RIDGE + 0.8)
    stovepipe(b, M, 4.0, 0.6, RIDGE - 0.6, RIDGE + 0.8)
    obj = b.finish(coll)
    empty("door", (0.0, HY + 0.1, FLOOR), coll, parent=obj, size=0.5)
