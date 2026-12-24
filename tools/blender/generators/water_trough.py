"""Plank water trough for horses, 2.4 m long, on two trestle legs, filled with water.

The trough runs along X; front (+Y) is the side horses drink from, the street side.
Origin at ground level in the middle. 0.75 m high.
"""

from logistically_blender import Part

KEY = "water_trough"
CLASS = "Prop"

L = 1.2
W = 0.35
TOP = 0.75
FLOOR = 0.4


def build(coll, M):
    p = Part("water_trough")
    wood = M["tank_wood"]
    # Splayed sides and flat ends round an open top, as one shell.
    outer = [(-L, -W * 0.7, FLOOR), (L, -W * 0.7, FLOOR), (L, W * 0.7, FLOOR), (-L, W * 0.7, FLOOR)]
    rim = [(-L, -W, TOP), (L, -W, TOP), (L, W, TOP), (-L, W, TOP)]
    inner = [(-L + 0.06, -W + 0.06, TOP), (L - 0.06, -W + 0.06, TOP), (L - 0.06, W - 0.06, TOP),
             (-L + 0.06, W - 0.06, TOP)]
    inner_floor = [(-L + 0.06, -W * 0.7 + 0.05, FLOOR + 0.06), (L - 0.06, -W * 0.7 + 0.05, FLOOR + 0.06),
                   (L - 0.06, W * 0.7 - 0.05, FLOOR + 0.06), (-L + 0.06, W * 0.7 - 0.05, FLOOR + 0.06)]
    p.loft(wood, [outer, rim, inner, inner_floor], cap_start=True, cap_end=True)
    zw = TOP - 0.08
    f = (zw - FLOOR - 0.06) / (TOP - FLOOR - 0.06)
    wy = W * 0.7 - 0.05 + (W - 0.06 - (W * 0.7 - 0.05)) * f
    p.block(M["water"], -L + 0.06, L - 0.06, -wy, wy, zw - 0.01, zw)
    # Two trestle legs.
    for x in (-0.8, 0.8):
        for s in (1, -1):
            p.beam(M["weathered"], (x, s * 0.4, 0.0), (x, s * 0.2, FLOOR), 0.08)
        p.block(M["weathered"], x - 0.05, x + 0.05, -0.32, 0.32, FLOOR - 0.1, FLOOR)
    p.finish(coll)
