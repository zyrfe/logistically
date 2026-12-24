"""Plain small works building, about 1870: a board-and-batten shed with a sheet-iron
roof, a big sliding door in the gable end, a man door, small windows along the sides,
a ridge ventilator and a stove pipe. Stands in for any business without a model of
its own, so it says "works" and nothing more.

The front (the big door) faces +Y. Origin at ground level in the middle of the
footprint. `door` is the big doorway at ground level.
"""

from logistically_blender import Part, empty
from logistically_build import battens, corner_boards, door, gable_roof, sliding_door, stovepipe, walls, window

KEY = "works_shed"
CLASS = "Building"

HX, HY = 5.0, 7.0
EAVE = 4.4
RIDGE = 6.6


def build(coll, M):
    b = Part("building")
    wall, dark = M["weathered"], M["weathered_dark"]
    b.block(M["stone"], -HX - 0.08, HX + 0.08, -HY - 0.08, HY + 0.08, 0.0, 0.25)
    walls(b, wall, -HX, HX, -HY, HY, 0.25, EAVE, RIDGE, "Y")
    corner_boards(b, dark, -HX, HX, -HY, HY, 0.25, EAVE)
    for face, x in (("+X", HX), ("-X", -HX)):
        battens(b, dark, face, x, -HY, HY, 0.25, EAVE, spacing=0.7)
        for y in (-4.5, -1.5, 1.5, 4.5):
            window(b, M, face, x, y, 2.0, w=1.0, h=1.0, frame="weathered_dark")
    gable_roof(b, M["roof_tin"], "Y", -HY - 0.3, HY + 0.3, -HX, HX, EAVE, RIDGE, overhang=0.35, t=0.1)
    # Ridge ventilator.
    b.block(dark, -0.5, 0.5, -2.0, 2.0, RIDGE - 0.3, RIDGE + 0.45)
    gable_roof(b, M["roof_tin"], "Y", -2.2, 2.2, -0.5, 0.5, RIDGE + 0.45, RIDGE + 0.75, overhang=0.2, t=0.06)
    sliding_door(b, M, "+Y", HY, -0.8, 0.25, 3.4, 3.4, "weathered_dark", boards="weathered")
    door(b, M, "+Y", HY, 3.4, 0.25, mat="weathered_dark", frame="weathered_dark")
    window(b, M, "+Y", HY, 0.0, EAVE + 0.3, w=0.8, h=0.8, frame="weathered_dark", muntins=False)
    door(b, M, "-Y", -HY, 2.5, 0.25, mat="weathered_dark", frame="weathered_dark")
    stovepipe(b, M, 2.6, -4.0, RIDGE - 1.2, RIDGE + 0.6)
    obj = b.finish(coll)
    empty("door", (-0.8, HY + 0.1, 0.25), coll, parent=obj, size=0.5)
