"""Company workers' cottage, about 1870: a plain one-storey board-and-batten dwelling,
unpainted, with a tarpaper roof, a door between two windows, a plank stoop and a stove
pipe. Built by the dozen.

The street side faces +Y. Origin at ground level in the middle of the footprint.
`door` is the front door at floor level.
"""

from logistically_blender import Part, empty
from logistically_build import battens, door, gable_roof, stovepipe, walls, window

KEY = "workers_cottage"
CLASS = "Building"

HX, HY = 3.2, 2.4
FLOOR = 0.4
EAVE = 3.0
RIDGE = 4.6


def build(coll, M):
    b = Part("building")
    wall, dark = M["weathered"], M["weathered_dark"]
    for x in (-HX + 0.3, 0.0, HX - 0.3):
        for y in (-HY + 0.3, HY - 0.3):
            b.block(M["timber"], x - 0.15, x + 0.15, y - 0.15, y + 0.15, 0.0, FLOOR)
    b.block(dark, -HX, HX, -HY, HY, FLOOR - 0.15, FLOOR)
    walls(b, wall, -HX, HX, -HY, HY, FLOOR, EAVE, RIDGE, "X")
    for face, y in (("+Y", HY), ("-Y", -HY)):
        battens(b, dark, face, y, -HX, HX, FLOOR, EAVE, spacing=0.5)
    for face, x in (("+X", HX), ("-X", -HX)):
        battens(b, dark, face, x, -HY, HY, FLOOR, EAVE, spacing=0.5)
    gable_roof(b, M["tarpaper"], "X", -HX - 0.25, HX + 0.25, -HY, HY, EAVE, RIDGE, overhang=0.3, t=0.1)

    door(b, M, "+Y", HY, 0.0, FLOOR, w=0.85, h=2.0, mat="weathered_dark", frame="weathered_dark")
    for x in (-1.9, 1.9):
        window(b, M, "+Y", HY, x, FLOOR + 0.8, w=0.7, h=1.0, frame="weathered_dark", muntins=False)
    window(b, M, "-Y", -HY, -1.2, FLOOR + 0.8, w=0.7, h=1.0, frame="weathered_dark", muntins=False)
    window(b, M, "+X", HX, 0.0, FLOOR + 0.8, w=0.7, h=1.0, frame="weathered_dark", muntins=False)
    b.block(M["plank_light"], -0.8, 0.8, HY, HY + 0.9, 0.0, FLOOR - 0.05)
    stovepipe(b, M, 1.4, -0.9, RIDGE - 0.8, RIDGE + 0.7)
    obj = b.finish(coll)
    empty("door", (0.0, HY + 0.1, FLOOR), coll, parent=obj, size=0.5)
