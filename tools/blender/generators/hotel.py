"""Two-storey frontier hotel, about 1870: a square front with a cornice hiding a low
gable roof, a verandah along the street with a balcony over it, rows of sash windows,
two chimneys. White with dark green trim.

The street side faces +Y. Origin at ground level in the middle of the footprint.
`door` is the front door at floor level.
"""

from logistically_blender import Part, empty
from logistically_build import chimney, corner_boards, door, gable_roof, posts_row, shed_roof, steps, walls, window

KEY = "hotel"
CLASS = "Building"

HX, Y0, Y1 = 6.0, -7.0, 6.0
FLOOR = 0.5
EAVE = 7.0
RIDGE = 8.6
FRONT_TOP = 9.0
BALCONY = 3.8
VERANDAH = 2.6


def build(coll, M):
    b = Part("building")
    wall, trim = M["paint_white"], M["trim_green"]
    b.block(M["stone"], -HX - 0.08, HX + 0.08, Y0 - 0.08, Y1, 0.0, FLOOR)
    walls(b, wall, -HX, HX, Y0, Y1, FLOOR, EAVE, RIDGE, "Y")
    corner_boards(b, M["window_frame"], -HX, HX, Y0, Y1, FLOOR, EAVE)
    gable_roof(b, M["shingle"], "Y", Y0 - 0.3, Y1, -HX, HX, EAVE, RIDGE, overhang=0.3)
    # Square front rising above the roof, with a bracketed cornice.
    b.block(wall, -HX - 0.1, HX + 0.1, Y1, Y1 + 0.2, FLOOR, FRONT_TOP)
    b.block(trim, -HX - 0.3, HX + 0.3, Y1 - 0.1, Y1 + 0.55, FRONT_TOP - 0.12, FRONT_TOP + 0.12)
    b.block(trim, -HX - 0.15, HX + 0.15, Y1, Y1 + 0.4, FRONT_TOP - 0.6, FRONT_TOP - 0.12)
    b.block(M["window_frame"], -4.0, 4.0, Y1 + 0.2, Y1 + 0.24, EAVE + 0.15, FRONT_TOP - 0.75)

    # Ground floor: door with side lights, windows. Upper floor: a door onto the balcony.
    door(b, M, "+Y", Y1 + 0.2, 0.0, FLOOR, w=1.4, h=2.5, mat="trim_green", transom=True)
    for x in (-4.4, -2.2, 2.2, 4.4):
        window(b, M, "+Y", Y1 + 0.2, x, FLOOR + 0.6, w=0.95, h=1.9, shutters="trim_green")
    door(b, M, "+Y", Y1 + 0.2, 0.0, BALCONY, w=1.0, h=2.3, mat="trim_green")
    for x in (-4.4, -2.2, 2.2, 4.4):
        window(b, M, "+Y", Y1 + 0.2, x, BALCONY + 0.5, w=0.9, h=1.7, shutters="trim_green")
    for face, x in (("+X", HX), ("-X", -HX)):
        for y in (-5.0, -2.0, 1.0, 4.0):
            window(b, M, face, x, y, FLOOR + 0.8, w=0.85, h=1.6)
            window(b, M, face, x, y, BALCONY + 0.5, w=0.85, h=1.6)
    for x in (-3.0, 0.0, 3.0):
        window(b, M, "-Y", Y0, x, BALCONY + 0.5, w=0.85, h=1.6)
    door(b, M, "-Y", Y0, -3.0, FLOOR, mat="trim_green")
    window(b, M, "-Y", Y0, 2.0, FLOOR + 0.8, w=0.85, h=1.6)

    # Verandah, balcony with railing, and the roof over the balcony.
    yo = Y1 + VERANDAH
    b.block(M["plank_light"], -HX - 0.3, HX + 0.3, Y1 + 0.2, yo, FLOOR - 0.12, FLOOR)
    b.block(M["timber"], -HX - 0.3, HX + 0.3, Y1 + 0.2, yo - 0.1, 0.0, FLOOR - 0.12)
    steps(b, M["plank_light"], -1.2, 1.2, yo, FLOOR, "+Y")
    posts_row(b, M["window_frame"], -HX, HX, yo - 0.15, FLOOR, EAVE - 0.6, 6)
    b.block(M["plank_light"], -HX - 0.3, HX + 0.3, Y1 + 0.2, yo, BALCONY - 0.15, BALCONY)
    b.block(trim, -HX - 0.3, HX + 0.3, yo - 0.08, yo, BALCONY - 0.45, BALCONY)
    for z in (BALCONY + 0.95, BALCONY + 0.15):
        b.block(M["window_frame"], -HX - 0.25, HX + 0.25, yo - 0.2, yo - 0.1, z, z + 0.08)
    k = 0
    x = -HX
    while x <= HX + 0.01:
        b.block(M["window_frame"], x - 0.02, x + 0.02, yo - 0.17, yo - 0.13, BALCONY + 0.15, BALCONY + 0.95)
        x += 0.25
        k += 1
    shed_roof(b, M["shingle"], -HX - 0.4, HX + 0.4, Y1 + 0.2, yo + 0.2, EAVE - 0.2, EAVE - 0.7)

    chimney(b, M["brick"], -3.0, -2.0, RIDGE - 1.0, RIDGE + 1.2)
    chimney(b, M["brick"], 3.0, -2.0, RIDGE - 1.0, RIDGE + 1.2)
    obj = b.finish(coll)
    empty("door", (0.0, Y1 + 0.3, FLOOR), coll, parent=obj, size=0.5)
