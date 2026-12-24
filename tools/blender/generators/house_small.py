"""Small frame house, about 1870: a storey and a half, gable end to the street,
clapboard painted white with dark green trim, a front porch, a brick chimney.

The street side faces +Y. Origin at ground level in the middle of the footprint.
`door` is the front door at floor level.
"""

from logistically_blender import Part, empty
from logistically_build import chimney, corner_boards, door, gable_roof, porch, walls, window

KEY = "house_small"
CLASS = "Building"

HX, Y0, Y1 = 3.0, -4.5, 3.0
FLOOR = 0.6
EAVE = 4.4
RIDGE = 6.9


def build(coll, M):
    b = Part("building")
    wall, trim = M["paint_white"], M["trim_green"]
    b.block(M["stone"], -HX - 0.08, HX + 0.08, Y0 - 0.08, Y1 + 0.08, 0.0, FLOOR)
    walls(b, wall, -HX, HX, Y0, Y1, FLOOR, EAVE, RIDGE, "Y")
    corner_boards(b, M["window_frame"], -HX, HX, Y0, Y1, FLOOR, EAVE)
    gable_roof(b, M["shingle"], "Y", Y0 - 0.35, Y1 + 0.35, -HX, HX, EAVE, RIDGE, overhang=0.35)

    door(b, M, "+Y", Y1, -1.3, FLOOR, mat="trim_green", transom=True)
    window(b, M, "+Y", Y1, 1.3, FLOOR + 0.8, shutters="trim_green")
    window(b, M, "+Y", Y1, 0.0, EAVE + 0.3, w=0.7, h=1.1, shutters="trim_green")
    window(b, M, "-Y", Y0, 0.0, EAVE + 0.3, w=0.7, h=1.1)
    window(b, M, "-Y", Y0, 1.4, FLOOR + 0.8)
    door(b, M, "-Y", Y0, -1.4, FLOOR, mat="trim_green")
    for face, x in (("+X", HX), ("-X", -HX)):
        for y in (-2.6, 0.9):
            window(b, M, face, x, y, FLOOR + 0.8, shutters="trim_green")
    porch(b, M, -HX, HX, Y1, Y1 + 1.8, FLOOR, 3.5, 3.1, posts=4, steps_u=-1.3)
    chimney(b, M["brick"], 0.0, -1.0, RIDGE - 1.0, RIDGE + 0.8)

    obj = b.finish(coll)
    empty("door", (-1.3, Y1 + 0.1, FLOOR), coll, parent=obj, size=0.5)
