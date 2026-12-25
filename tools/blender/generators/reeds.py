"""Bulrushes at the water's edge, about 1.7 m high, with dark heads. They stand in up to 0.3 m
of water.

Origin on the ground in the middle. No front; turn copies at random.
"""

import math

import logistically_flora as flora
from logistically_sculpt import Sculpt, polar

KEY = "reeds"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    flora.blades(s, rng, "grass", 20, 0.4, 1.55, 0.1, lean=0.22)
    for k in range(5):
        a, r = k * 137.5 + 30, 0.3 * math.sqrt((k + 0.4) / 5)
        foot, top = polar(r, a, -0.03), polar(r * 1.35, a, rng.uniform(1.35, 1.72))
        s.blade("grass", foot, top, 0.05)
        s.tube("reed_head", [top - (top - foot) * 0.17, top], [0.05, 0.0], 3)
    s.finish("reeds", coll, M)
