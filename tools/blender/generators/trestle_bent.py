"""One timber trestle bent: four posts (the inner two plumb under the stringers, the
outer two battered 1 in 6), a cap, a mudsill on stone footings, and sway bracing.
Stands across the track, which runs along Y.

Origin at ground level on the footings' centre. The `top` empty marks the top of the
cap on the centreline, 6.0 m up: the underside of the stringers of `trestle_deck`,
which is 0.85 m below top of rail. Meant to be scaled along Z only (by the height
wanted / 6.0, say 0.3 to 2.5) to fit the ground under the deck; the cap stays the same
width and the batter steepens. For taller bridges, stack scaled bents, each standing
on the cap of the one below.
"""

from logistically_blender import Part, empty

KEY = "trestle_bent"
CLASS = "Structure"

HEIGHT = 6.0
CAP = 0.3
SILL = 0.3
INNER = 0.75
OUTER_TOP = 1.35
OUTER_FOOT = OUTER_TOP + (HEIGHT - CAP - SILL) / 6


def build(coll, M):
    p = Part("bent")
    timber = M["timber"]
    top_post = HEIGHT - CAP
    for s in (1, -1):
        p.block(M["stone"], s * OUTER_FOOT - 0.45, s * OUTER_FOOT + 0.45, -0.45, 0.45, -0.2, 0.05)
        p.block(M["stone"], s * INNER - 0.35, s * INNER + 0.35, -0.4, 0.4, -0.2, 0.05)
        p.block(timber, s * INNER - 0.15, s * INNER + 0.15, -0.15, 0.15, SILL, top_post)
        p.beam(timber, (s * OUTER_FOOT, 0.0, SILL), (s * OUTER_TOP, 0.0, top_post), 0.3)
    p.block(timber, -OUTER_FOOT - 0.5, OUTER_FOOT + 0.5, -0.17, 0.17, 0.05, SILL)
    p.block(timber, -OUTER_TOP - 0.45, OUTER_TOP + 0.45, -0.18, 0.18, top_post, HEIGHT)
    # Sway braces on both faces, and a girt half way up.
    zb0, zb1 = SILL + 0.3, top_post - 0.2
    for yy, sign in ((0.19, 1), (-0.19, -1)):
        xa = OUTER_FOOT - (OUTER_FOOT - OUTER_TOP) * (zb0 - SILL) / (top_post - SILL)
        xb = OUTER_FOOT - (OUTER_FOOT - OUTER_TOP) * (zb1 - SILL) / (top_post - SILL)
        p.beam(timber, (-sign * xa, yy, zb0), (sign * xb, yy, zb1), 0.07, 0.22, up=(0, 1, 0))
    zg = (SILL + top_post) / 2
    xg = OUTER_FOOT - (OUTER_FOOT - OUTER_TOP) * (zg - SILL) / (top_post - SILL)
    p.block(timber, -xg - 0.2, xg + 0.2, 0.15, 0.25, zg - 0.1, zg + 0.1)
    p.block(timber, -xg - 0.2, xg + 0.2, -0.25, -0.15, zg - 0.1, zg + 0.1)
    obj = p.finish(coll)
    empty("top", (0.0, 0.0, HEIGHT), coll, parent=obj, size=0.6, display="SINGLE_ARROW")
