"""Hitching rail outside a store or hotel: a round rail on three posts, 4 m long,
with an iron ring on each post for the reins.

The rail runs along X, parallel to the street front of the building behind it; the
front (+Y) faces the street. Origin at ground level in the middle. 1.1 m high.
"""

from logistically_blender import Part

KEY = "hitching_rail"
CLASS = "Prop"


def build(coll, M):
    p = Part("hitching_rail")
    wood = M["weathered"]
    for x in (-1.9, 0.0, 1.9):
        p.block(wood, x - 0.08, x + 0.08, -0.08, 0.08, -0.1, 1.05)
        p.lathe(M["iron"], "Y", (x, 0.1, 0.8), [(0.05, -0.012), (0.065, 0.0), (0.05, 0.012), (0.035, 0.0)], 6,
                wrap=True)
    p.cylinder(wood, "X", (0.0, 0.0, 1.1), 0.065, 4.1, 6)
    p.finish(coll)
