"""Timber mine headframe, about 1870: a four-post tower over the shaft with raking
back braces, a sheave wheel at the top, a landing where cars are tipped into a chute,
and a hoist house with its boiler stack behind.

The front (the tipping chute) faces +Y; the hoist house is behind, at -Y. Origin at
ground level in the middle of the whole footprint. The `sheave` object turns about its local X
axis at its origin, the wheel's axle. `shaft` marks the top of the shaft collar;
`chute_mouth` the end of the tipping chute.
"""

import math

from logistically_blender import Part, empty
from logistically_build import gable_roof, ladder, recentre, walls, window

KEY = "mine_headframe"
CLASS = "Structure"

BASE = 2.0  # half width of the tower at the ground
TOP = 1.1  # and at the sheave deck
DECK_Z = 14.0
SHEAVE_R = 1.4
LANDING = 4.0
HOUSE = (-4.0, 4.0, -17.0, -10.0)  # x0, x1, y0, y1


def build(coll, M):
    b = Part("headframe")
    timber, iron, wood = M["timber"], M["iron"], M["weathered"]

    def leg(sx, sy, z):
        r = BASE + (TOP - BASE) * z / DECK_Z
        return (sx * r, sy * r, z)

    for sx in (1, -1):
        for sy in (1, -1):
            b.block(M["stone"], sx * BASE - 0.35, sx * BASE + 0.35, sy * BASE - 0.35, sy * BASE + 0.35, 0.0, 0.3)
            b.beam(timber, leg(sx, sy, 0.0), leg(sx, sy, DECK_Z), 0.32)
    # Girts and X braces on all four faces.
    levels = (0.3, 4.0, 8.0, 11.5, DECK_Z - 0.2)
    for z0, z1 in zip(levels, levels[1:]):
        for (ax, ay), (bx, by) in (((1, 1), (1, -1)), ((-1, 1), (-1, -1)), ((1, 1), (-1, 1)), ((1, -1), (-1, -1))):
            b.beam(timber, leg(ax, ay, z1), leg(bx, by, z1), 0.2)
            b.beam(timber, leg(ax, ay, z0), leg(bx, by, z1), 0.1, 0.2)
            b.beam(timber, leg(bx, by, z0), leg(ax, ay, z1), 0.1, 0.2)
    # Raking back braces down to the hoist house side.
    for sx in (1, -1):
        b.beam(timber, leg(sx, -1, DECK_Z - 0.5), (sx * 1.6, -9.0, 0.2), 0.3)
        b.block(M["stone"], sx * 1.6 - 0.4, sx * 1.6 + 0.4, -9.4, -8.6, 0.0, 0.3)
        b.beam(timber, leg(sx, -1, 6.0), (sx * 1.6, -5.5, 3.2), 0.18)
    # Sheave deck and bearings.
    b.block(timber, -TOP - 0.3, TOP + 0.3, -TOP - 0.3, TOP + 0.3, DECK_Z, DECK_Z + 0.25)
    for x in (-0.45, 0.45):
        b.block(iron, x - 0.1, x + 0.1, -0.25, 0.25, DECK_Z + 0.25, DECK_Z + SHEAVE_R + 0.2)
    # Shaft collar with the dark shaft, the landing and its tipping chute.
    b.block(timber, -1.6, 1.6, -1.6, 1.6, 0.0, 0.6)
    b.block(M["doorway"], -1.1, 1.1, -1.1, 1.1, 0.6, 0.62)
    b.block(M["plank_light"], -BASE + 0.2, BASE - 0.2, -BASE + 0.2, BASE + 1.6, LANDING - 0.15, LANDING)
    b.block(M["doorway"], -1.0, 1.0, -1.0, 1.0, LANDING, LANDING + 0.02)
    for x in (-1.0, 1.0):
        b.block(timber, x - 0.12, x + 0.12, BASE + 1.4, BASE + 1.6, 0.0, LANDING)
    b.loft(wood, [[(-0.9, BASE + 1.0, LANDING - 0.4), (0.9, BASE + 1.0, LANDING - 0.4),
                   (0.9, BASE + 1.0, LANDING - 0.1), (-0.9, BASE + 1.0, LANDING - 0.1)],
                  [(-0.7, BASE + 4.0, 2.4), (0.7, BASE + 4.0, 2.4), (0.7, BASE + 4.0, 2.6), (-0.7, BASE + 4.0, 2.6)]])
    for x in (-0.8, 0.8):
        b.beam(wood, (x, BASE + 1.0, LANDING - 0.1), (x, BASE + 4.0, 2.75), 0.06, 0.4)
    b.block(timber, -0.8, 0.8, BASE + 3.6, BASE + 3.9, 0.0, 2.4)
    ladder(b, timber, -BASE + 0.1, -BASE - 0.3, -BASE - 0.3, 0.0, LANDING)

    # Hoist house with a boiler stack, and the rope from the drum up to the sheave.
    x0, x1, y0, y1 = HOUSE
    b.block(M["stone"], x0 - 0.1, x1 + 0.1, y0 - 0.1, y1 + 0.1, 0.0, 0.4)
    walls(b, wood, x0, x1, y0, y1, 0.4, 4.2, 6.2, "Y")
    gable_roof(b, M["roof_tin"], "Y", y0 - 0.3, y1 + 0.3, x0, x1, 4.2, 6.2, overhang=0.35, t=0.1)
    for y in (-15.0, -12.0):
        window(b, M, "+X", x1, y, 1.8, w=0.9, h=1.2, frame="weathered_dark")
        window(b, M, "-X", x0, y, 1.8, w=0.9, h=1.2, frame="weathered_dark")
    b.block(M["doorway"], -0.8, 0.8, y1, y1 + 0.05, 0.4, 3.2)
    b.cylinder(M["sheet_iron"], "Z", (2.0, -15.5, 8.0), 0.35, 11.0, 10)
    for k in range(3):
        a = 2 * math.pi * k / 3
        b.beam(M["iron"], (2.0, -15.5, 12.5), (2.0 + 4.0 * math.cos(a), -15.5 + 4.0 * math.sin(a), 0.4), 0.02)
    rope_from = (0.0, -SHEAVE_R * 0.75, DECK_Z + 0.25 + SHEAVE_R + SHEAVE_R * 0.6)
    b.beam(iron, rope_from, (0.0, y1 - 0.2, 2.6), 0.04)
    b.beam(iron, (0.0, SHEAVE_R - 0.05, DECK_Z + 0.25 + SHEAVE_R), (0.0, SHEAVE_R - 0.05, LANDING + 2.0), 0.04)
    obj = b.finish(coll)
    dx, dy = recentre(obj)

    # Sheave wheel: rim, hub and spokes.
    w = Part("sheave")
    r = SHEAVE_R
    w.lathe(iron, "X", (0, 0, 0), [(r - 0.12, -0.08), (r, -0.1), (r, 0.1), (r - 0.12, 0.08)], 20, wrap=True)
    w.cylinder(iron, "X", (0, 0, 0), 0.15, 1.0, 8)
    for k in range(8):
        a = 2 * math.pi * k / 8
        w.beam(iron, (0, 0.12 * math.cos(a), 0.12 * math.sin(a)), (0, (r - 0.1) * math.cos(a), (r - 0.1) * math.sin(a)), 0.05)
    w.finish(coll, location=(-dx, -dy, DECK_Z + 0.25 + SHEAVE_R), parent=obj)

    empty("shaft", (-dx, -dy, 0.6), coll, parent=obj, size=0.8)
    empty("chute_mouth", (-dx, BASE + 4.0 - dy, 2.5), coll, parent=obj, size=0.4, display="SINGLE_ARROW")
