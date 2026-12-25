"""New rails stacked on timbers: ten 9 m (30 ft) lengths along Y, about 1.4 m wide.

Origin on the ground in the middle.
"""

from logistically_blender import Part

KEY = "rail_stack"
CLASS = "Prop"


RAIL = ((-0.065, 0.0), (0.065, 0.0), (0.02, 0.035), (0.034, 0.125), (-0.034, 0.125), (-0.02, 0.035))


def build(coll, M):
    p = Part("rails")
    z = 0.0
    for n in (6, 4):
        for y in (-3.2, 0.0, 3.2):
            p.block(M["timber"], -0.75, 0.75, y - 0.1, y + 0.1, z - (0.05 if z == 0.0 else 0.0), z + 0.14)
        z += 0.14
        for k in range(n):
            x = (k - (n - 1) / 2) * 0.22
            slip = 0.09 * ((k * 7 + n) % 5 - 2)
            p.prism(M["rail_rust"], "Y", [(x + u, z + v) for u, v in RAIL], slip - 4.55, slip + 4.55)
        z += 0.125
    p.finish(coll)
