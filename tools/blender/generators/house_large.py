"""Large frame house, about 1870: two storeys, a side-gabled main block with a gabled
wing to the street, a porch in the angle between them, two chimneys. Cream clapboard
with brown trim.

The street side faces +Y. Origin at ground level in the middle of the footprint.
`door` is the front door at floor level.
"""

from logistically_blender import Part, empty
from logistically_build import chimney, corner_boards, door, gable_roof, porch, walls, window

KEY = "house_large"
CLASS = "Building"

FLOOR = 0.7
EAVE = 6.6
# Main block, ridge along X.
MX0, MX1, MY0, MY1 = -5.2, 3.2, -4.4, 1.0
M_RIDGE = 9.4
# Wing to the street, ridge along Y.
WX0, WX1, WY1 = -0.3, 4.5, 4.4
W_RIDGE = 9.0


def build(coll, M):
    b = Part("building")
    wall, trim = M["paint_cream"], M["trim_brown"]
    b.block(M["stone"], MX0 - 0.08, MX1 + 0.08, MY0 - 0.08, MY1 + 0.08, 0.0, FLOOR)
    b.block(M["stone"], WX0 - 0.08, WX1 + 0.08, MY0, WY1 + 0.08, 0.0, FLOOR)
    walls(b, wall, MX0, MX1, MY0, MY1, FLOOR, EAVE, M_RIDGE, "X")
    walls(b, wall, WX0, WX1, (MY0 + MY1) / 2, WY1, FLOOR, EAVE, W_RIDGE, "Y")
    corner_boards(b, trim, MX0, MX1, MY0, MY1, FLOOR, EAVE)
    corner_boards(b, trim, WX0, WX1, MY1, WY1, FLOOR, EAVE)
    b.block(trim, MX0 - 0.05, MX1 + 0.05, MY0 - 0.05, MY1 + 0.05, 3.55, 3.7)
    b.block(trim, WX0 - 0.05, WX1 + 0.05, MY1, WY1 + 0.05, 3.55, 3.7)
    gable_roof(b, M["shingle"], "X", MX0 - 0.4, MX1 + 0.4, MY0, MY1, EAVE, M_RIDGE, overhang=0.45)
    gable_roof(b, M["shingle"], "Y", (MY0 + MY1) / 2, WY1 + 0.4, WX0, WX1, EAVE, W_RIDGE, overhang=0.45)

    wc = (WX0 + WX1) / 2
    for z in (FLOOR + 0.8, 4.1):
        for dx in (-1.2, 1.2):
            window(b, M, "+Y", WY1, wc + dx, z, w=0.85, h=1.5, frame="window_frame", shutters="trim_brown")
    window(b, M, "+Y", WY1, wc, EAVE + 0.5, w=0.6, h=0.9)
    door(b, M, "+Y", MY1, -2.6, FLOOR, mat="trim_brown", transom=True)
    window(b, M, "+Y", MY1, -4.2, FLOOR + 0.8, w=0.85, h=1.5, shutters="trim_brown")
    for x in (-4.2, -2.6, -1.0):
        window(b, M, "+Y", MY1, x, 4.1, w=0.85, h=1.5, shutters="trim_brown")
    for x in (-3.8, -1.5, 1.8):
        for z in (FLOOR + 0.8, 4.1):
            window(b, M, "-Y", MY0, x, z, w=0.85, h=1.5)
    for y in (-3.0, -0.6):
        for z in (FLOOR + 0.8, 4.1):
            window(b, M, "-X", MX0, y, z, w=0.85, h=1.5, shutters="trim_brown")
    for y in (-3.0, 2.8):
        for z in (FLOOR + 0.8, 4.1):
            window(b, M, "+X", WX1 if y > MY1 else MX1, y, z, w=0.85, h=1.5, shutters="trim_brown")
    window(b, M, "+X", WX1, -1.2, FLOOR + 0.8, w=0.85, h=1.5, shutters="trim_brown")
    porch(b, M, MX0, WX0, MY1, MY1 + 2.2, FLOOR, 3.6, 3.2, posts=4, steps_u=-2.6, post="window_frame")
    chimney(b, M["brick"], -3.3, -1.7, M_RIDGE - 1.2, M_RIDGE + 0.9)
    chimney(b, M["brick"], 2.0, -1.7, M_RIDGE - 1.2, M_RIDGE + 0.9)

    obj = b.finish(coll)
    empty("door", (-2.6, MY1 + 0.1, FLOOR), coll, parent=obj, size=0.5)
