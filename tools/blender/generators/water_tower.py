"""Wooden water tower, about 1870: hooped stave tank on an eight-post timber frame,
conical shingled roof, and a counterweighted spout on the track side.

The track side faces +Y. Origin at ground level under the middle of the tank. The
`spout` object turns about its hinge (its origin) about its local X axis; the
`track_centre` empty marks where the track's centreline should run.
"""

import math

from logistically_blender import Part, empty, rot

KEY = "water_tower"
CLASS = "Structure"

DECK_Z = 5.0
TANK_R = 3.2
TANK_TOP = 8.8


def build(coll, M):
    b = Part("tower")
    timber, iron = M["timber"], M["iron"]

    # Eight battered posts on footings, girts and cross braces.
    n = 8
    base_r, top_r = 2.9, 2.3

    def post(k, z):
        a = 2 * math.pi * (k + 0.5) / n
        r = base_r + (top_r - base_r) * z / DECK_Z
        return (r * math.cos(a), r * math.sin(a), z)

    for k in range(n):
        x, y, _ = post(k, 0.0)
        b.block(M["stone"], x - 0.3, x + 0.3, y - 0.3, y + 0.3, 0.0, 0.25)
        b.beam(timber, post(k, 0.2), post(k, DECK_Z), 0.25)
        for z0, z1 in ((0.4, 2.6), (2.6, 4.8)):
            b.beam(timber, post(k, z0), post(k + 1, z1), 0.08, 0.15)
            b.beam(timber, post(k + 1, z0), post(k, z1), 0.08, 0.15)
        for z in (2.6, 4.8):
            b.beam(timber, post(k, z), post(k + 1, z), 0.12, 0.2)

    # Deck, tank with iron hoops, roof and finial.
    b.lathe(timber, "Z", (0, 0, 0), [(0.0, DECK_Z), (TANK_R + 0.35, DECK_Z), (TANK_R + 0.35, DECK_Z + 0.25),
                                    (0.0, DECK_Z + 0.25)], 16)
    b.lathe(M["tank_wood"], "Z", (0, 0, 0), [(0.0, DECK_Z + 0.25), (TANK_R, DECK_Z + 0.25),
                                            (TANK_R - 0.1, TANK_TOP), (0.0, TANK_TOP)], 24)
    for z in (5.6, 6.3, 7.0, 7.7, 8.4):
        r = TANK_R - 0.1 * (z - DECK_Z - 0.25) / (TANK_TOP - DECK_Z - 0.25)
        b.lathe(iron, "Z", (0, 0, z), [(r - 0.02, -0.04), (r + 0.03, -0.04), (r + 0.03, 0.04), (r - 0.02, 0.04)],
                24, wrap=True)
    b.lathe(M["shingle"], "Z", (0, 0, 0), [(0.0, TANK_TOP - 0.05), (TANK_R + 0.3, TANK_TOP - 0.05),
                                          (TANK_R + 0.3, TANK_TOP + 0.08), (0.3, 10.45), (0.0, 10.5)], 24)
    b.lathe(iron, "Z", (0, 0, 0), [(0.06, 10.4), (0.06, 10.75), (0.12, 10.8), (0.0, 10.95)], 8)

    # Ladder up one post to the deck, on the side away from the track.
    for x in (-0.25, 0.25):
        b.beam(timber, (x, -2.95, 0.0), (x, -2.4, DECK_Z), 0.07)
    for k in range(1, 15):
        z = k * DECK_Z / 15
        y = -2.95 + 0.55 * z / DECK_Z
        b.beam(timber, (-0.25, y, z), (0.25, y, z), 0.04)

    # Spout outlet and hinge on the track side of the tank.
    b.cylinder(iron, "Y", (0, TANK_R - 0.05, 5.75), 0.22, 0.3, 10)
    b.block(iron, -0.3, 0.3, TANK_R - 0.05, TANK_R + 0.25, 5.5, 6.0)
    obj = b.finish(coll)

    # The spout, raised about 35 degrees, with its counterweight rope to the roof.
    hinge = (0.0, TANK_R + 0.2, 5.75)
    sp = Part("spout")
    up = rot("X", 35.0)
    sp.cylinder(iron, "Y", (0, 1.3, 0), 0.18, 2.6, 10, xf=up)
    sp.lathe(iron, "Y", (0, 0, 0), [(0.18, 2.55), (0.26, 2.7), (0.26, 2.9), (0.0, 2.92)], 10, xf=up)
    sp.beam(M["rope"], (0, 2.3 * math.cos(math.radians(35)), 2.3 * math.sin(math.radians(35))),
            (0, -0.1, TANK_TOP + 0.3 - hinge[2]), 0.03)
    sp.finish(coll, location=hinge, parent=obj)

    empty("track_centre", (0.0, 5.6, 0.0), coll, parent=obj, size=1.0, display="SINGLE_ARROW")
