"""Trackside coal and dry-bulk loading bin, about 1870: a plank bin with a hopper
bottom on a braced timber trestle, a ladder and a lean-to roof, and a hinged chute
that swings down over the car on the track.

The track side faces +Y. Origin at ground level under the middle of the bin.
`track_centre` marks the track's centreline. The `spout` object (the chute) turns about
its local X axis at its hinge, its origin; as modelled it is raised 30 degrees and
clear of trains, and turning it by -50 degrees lowers it to 20 degrees below level
with its mouth over the track centreline, about 3.5 m above the origin. The
`chute_mouth` empty (a child of `spout`) marks where the load leaves the chute.
"""

import math

from logistically_blender import Part, empty, rot
from logistically_build import ladder

KEY = "coal_chute"
CLASS = "Structure"

BX, BY0, BY1 = 2.8, -2.4, 1.6  # bin half width and its back and front faces
BIN_FLOOR = 5.0
BIN_TOP = 8.2
HINGE = (0.0, 1.85, 4.6)
CHUTE_LEN = 3.2
RAISED = 30.0
WORKING = -20.0


def build(coll, M):
    b = Part("bin")
    timber, wood, iron = M["timber"], M["car_wood"], M["iron"]

    # Trestle: three bents of three posts, with girts and braces.
    xs = (-BX + 0.2, 0.0, BX - 0.2)
    ys = (BY0 + 0.2, (BY0 + BY1) / 2, BY1 - 0.2)
    for x in xs:
        for y in ys:
            b.block(M["stone"], x - 0.3, x + 0.3, y - 0.3, y + 0.3, 0.0, 0.25)
            b.block(timber, x - 0.13, x + 0.13, y - 0.13, y + 0.13, 0.25, BIN_FLOOR - 0.6)
    for y in ys:
        b.block(timber, -BX, BX, y - 0.12, y + 0.12, BIN_FLOOR - 0.85, BIN_FLOOR - 0.6)
        b.block(timber, -BX + 0.1, BX - 0.1, y - 0.08, y + 0.08, 2.2, 2.4)
        for xa, xb in ((xs[0], xs[1]), (xs[1], xs[2])):
            b.beam(timber, (xa, y + 0.15, 0.4), (xb, y + 0.15, 2.2), 0.06, 0.16)
            b.beam(timber, (xb, y - 0.15, 2.4), (xa, y - 0.15, BIN_FLOOR - 0.9), 0.06, 0.16)
    for x in (xs[0], xs[2]):
        b.block(timber, x - 0.08, x + 0.08, BY0 + 0.1, BY1 - 0.1, 2.4, 2.56)
        b.beam(timber, (x + 0.16, ys[0], 0.4), (x + 0.16, ys[2], BIN_FLOOR - 0.9), 0.06, 0.16)

    # Hopper bottom sloping to a gate on the track side.
    top = [(-BX, BY0, BIN_FLOOR), (BX, BY0, BIN_FLOOR), (BX, BY1, BIN_FLOOR), (-BX, BY1, BIN_FLOOR)]
    bot = [(-0.4, BY1 - 0.9, BIN_FLOOR - 0.7), (0.4, BY1 - 0.9, BIN_FLOOR - 0.7),
           (0.4, BY1, BIN_FLOOR - 0.7), (-0.4, BY1, BIN_FLOOR - 0.7)]
    b.loft(wood, [bot, top])
    # Gate box and the hinge brackets for the chute.
    b.block(iron, -0.45, 0.45, BY1 - 0.1, HINGE[1] - 0.05, BIN_FLOOR - 0.9, BIN_FLOOR - 0.3)
    for x in (-0.42, 0.42):
        b.block(iron, x - 0.04, x + 0.04, BY1, HINGE[1] + 0.1, HINGE[2] - 0.15, BIN_FLOOR - 0.5)

    # The bin: plank walls with corner posts and iron tie rods, a lean-to roof.
    b.block(wood, -BX, BX, BY0, BY1, BIN_FLOOR, BIN_TOP)
    for x in (-BX, BX):
        for y in (BY0, BY1):
            b.block(timber, x - 0.15, x + 0.15, y - 0.15, y + 0.15, BIN_FLOOR - 0.6, BIN_TOP + 0.1)
    for z in (BIN_FLOOR + 0.6, BIN_FLOOR + 1.8, BIN_FLOOR + 3.0):
        b.block(timber, -BX - 0.1, BX + 0.1, BY0 - 0.1, BY1 + 0.1, z - 0.1, z + 0.1)
    roof = [(BY0 - 0.5, BIN_TOP + 1.2), (BY1 + 0.6, BIN_TOP + 0.35), (BY1 + 0.6, BIN_TOP + 0.23),
            (BY0 - 0.5, BIN_TOP + 1.08)]
    b.prism(M["roof_tin"], "X", roof, -BX - 0.4, BX + 0.4)
    b.prism(wood, "X", [(BY0, BIN_TOP), (BY1, BIN_TOP), (BY1, BIN_TOP + 0.3), (BY0, BIN_TOP + 1.1)], -BX, BX)
    # Filling hatch in the back wall at the top, and a ladder up to it with a landing.
    b.block(M["doorway"], -0.7, 0.7, BY0 - 0.03, BY0, BIN_TOP - 1.2, BIN_TOP - 0.1)
    b.block(M["plank_light"], -1.2, 1.2, BY0 - 1.0, BY0, BIN_TOP - 1.3, BIN_TOP - 1.2)
    ladder(b, timber, 1.0, BY0 - 1.5, BY0 - 0.95, 0.0, BIN_TOP - 1.2)
    obj = b.finish(coll)

    # The chute: an open trough, raised clear of trains.
    c = Part("spout")
    up = rot("X", RAISED)
    L = CHUTE_LEN
    c.block(iron, -0.38, 0.38, 0.0, L, -0.12, -0.08, xf=up)
    for x in (-0.38, 0.38):
        c.block(iron, x - 0.03, x + 0.03, 0.0, L, -0.1, 0.22, xf=up)
    c.block(timber, -0.45, 0.45, L - 0.1, L, -0.14, 0.25, xf=up)
    # Chain from the chute's end up to the bin, to hold it raised.
    a = math.radians(RAISED)
    tip = (0.0, (L - 0.2) * math.cos(a), (L - 0.2) * math.sin(a) + 0.2)
    c.beam(iron, tip, (0.0, BY1 - HINGE[1] + 0.05, BIN_TOP - HINGE[2] - 0.2), 0.03)
    spout = c.finish(coll, location=HINGE, parent=obj)
    mouth = (0.0, HINGE[1] + L * math.cos(a), HINGE[2] + L * math.sin(a) - 0.1)
    empty("chute_mouth", mouth, coll, parent=spout, size=0.3, display="SINGLE_ARROW")

    reach = math.cos(math.radians(WORKING)) * L
    empty("track_centre", (0.0, HINGE[1] + reach, 0.0), coll, parent=obj, size=1.0, display="SINGLE_ARROW")
