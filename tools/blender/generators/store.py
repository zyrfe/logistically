"""False-front general store, about 1870: a plain gable-roofed shop of weathered
boards hidden behind a tall square painted front with a cornice and a blank sign
board, big display windows, and a covered boardwalk.

The street side faces +Y. Origin at ground level in the middle of the footprint.
`door` is the front door at floor level. The sign board is left blank.
"""

from logistically_blender import Part, empty
from logistically_build import battens, door, gable_roof, posts_row, shed_roof, steps, walls, window

KEY = "store"
CLASS = "Building"

HX, Y0, Y1 = 3.6, -7.5, 5.5
FLOOR = 0.5
EAVE = 4.2
RIDGE = 6.0
FRONT_TOP = 7.4
WALK = 2.6


def build(coll, M):
    b = Part("building")
    body, front, trim = M["weathered"], M["paint_cream"], M["trim_brown"]
    b.block(M["timber"], -HX - 0.05, HX + 0.05, Y0 - 0.05, Y1, 0.0, FLOOR)
    walls(b, body, -HX, HX, Y0, Y1, FLOOR, EAVE, RIDGE, "Y")
    for face, x in (("+X", HX), ("-X", -HX)):
        battens(b, M["weathered_dark"], face, x, Y0, Y1, FLOOR, EAVE, spacing=0.7)
    gable_roof(b, M["tarpaper"], "Y", Y0 - 0.3, Y1, -HX, HX, EAVE, RIDGE, overhang=0.3)

    # The false front, a little wider than the building, with cornice and sign board.
    fx = HX + 0.3
    b.block(front, -fx, fx, Y1, Y1 + 0.2, 0.0, FRONT_TOP)
    b.block(trim, -fx - 0.15, fx + 0.15, Y1 - 0.05, Y1 + 0.45, FRONT_TOP - 0.1, FRONT_TOP + 0.12)
    b.block(trim, -fx - 0.05, fx + 0.05, Y1, Y1 + 0.35, FRONT_TOP - 0.4, FRONT_TOP - 0.1)
    for x in (-fx, fx):
        b.block(trim, x - 0.15, x + 0.15, Y1 + 0.2, Y1 + 0.3, 0.0, FRONT_TOP - 0.1)
    b.block(trim, -2.8, 2.8, Y1 + 0.2, Y1 + 0.26, 5.0, 6.6)
    b.block(M["window_frame"], -2.65, 2.65, Y1 + 0.26, Y1 + 0.28, 5.12, 6.48)
    window(b, M, "+Y", Y1 + 0.2, 0.0, 4.0, w=0.9, h=0.8, muntins=False)
    # Display windows either side of a double door.
    for x in (-2.15, 2.15):
        b.block(M["window_frame"], x - 1.2, x + 1.2, Y1 + 0.2, Y1 + 0.25, FLOOR, FLOOR + 0.6)
        window(b, M, "+Y", Y1 + 0.2, x, FLOOR + 0.6, w=2.1, h=2.0, muntins=False)
        b.block(M["window_frame"], x - 0.03, x + 0.03, Y1 + 0.2, Y1 + 0.27, FLOOR + 0.6, FLOOR + 2.6)
    door(b, M, "+Y", Y1 + 0.2, 0.0, FLOOR, w=1.5, h=2.5, mat="trim_brown", transom=True)

    # Covered boardwalk.
    b.block(M["plank_light"], -fx - 0.2, fx + 0.2, Y1 + 0.2, Y1 + WALK, FLOOR - 0.12, FLOOR)
    b.block(M["timber"], -fx - 0.2, fx + 0.2, Y1 + 0.2, Y1 + WALK - 0.1, 0.0, FLOOR - 0.12)
    posts_row(b, trim, -fx, fx, Y1 + WALK - 0.15, FLOOR, 3.4, 4)
    shed_roof(b, M["tarpaper"], -fx - 0.2, fx + 0.2, Y1 + 0.2, Y1 + WALK + 0.15, 3.85, 3.45)
    steps(b, M["plank_light"], -1.0, 1.0, Y1 + WALK, FLOOR, "+Y")
    # A hitching rail.
    b.beam(M["timber"], (-fx, Y1 + WALK + 1.0, 0.95), (-1.4, Y1 + WALK + 1.0, 0.95), 0.08)
    for x in (-fx, -1.4):
        b.block(M["timber"], x - 0.06, x + 0.06, Y1 + WALK + 0.94, Y1 + WALK + 1.06, 0.0, 1.0)

    # Side windows, back door with a lean-to store room.
    for face, x in (("+X", HX), ("-X", -HX)):
        for y in (-3.5, 0.5):
            window(b, M, face, x, y, FLOOR + 1.0, w=0.8, h=1.2)
    door(b, M, "-Y", Y0, 1.6, FLOOR, mat="weathered_dark")
    b.block(body, -HX + 0.3, -0.5, Y0 - 2.2, Y0, 0.0, 2.6)
    shed_roof(b, M["tarpaper"], -HX + 0.1, -0.3, Y0 - 2.4, Y0, 3.0, 2.5, low_side="-Y")
    b.cylinder(M["iron"], "Z", (1.2, -4.0, RIDGE - 0.3), 0.08, 1.5, 8)

    obj = b.finish(coll)
    empty("door", (0.0, Y1 + 0.3, FLOOR), coll, parent=obj, size=0.5)
