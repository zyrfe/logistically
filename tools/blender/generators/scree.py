"""Scree: a low fan of small angular stones about 7 m across, nearly flat, widest towards +Y
(downhill).

Origin on the ground under the middle; the base goes a little below it to bed into slopes.
"""

import math

from mathutils import Vector

from logistically_flora import seeded
from logistically_rocks import stone
from logistically_sculpt import Sculpt, Solid, polar

KEY = "scree"
CLASS = "Prop"


def build(coll, M):
    rng = seeded(KEY)
    s = Sculpt()
    # The bed of fine stuff the stones lie in.
    rim = [polar((3.1 if 20 < a < 160 else 2.4) * (0.62 if i % 2 else 1.0) * rng.uniform(0.85, 1.1), a, -0.05)
           for i, a in enumerate(range(0, 360, 30))]
    n = len(rim)
    s.add(Solid([Vector((0, -0.3, 0.2))] + rim, [(0, 1 + k, 1 + (k + 1) % n) for k in range(n)], "gravel", "bed"))
    for k in range(33):
        p = polar(3.1 * ((k + 0.5) / 33) ** 0.55, k * 137.5 + rng.uniform(-25, 25))
        p.x *= 1.0 + 0.1 * p.y
        size = rng.uniform(0.17, 0.36) * (1.0 + 0.1 * p.y)
        stone(s, rng, (p.x, p.y + 0.2, max(0.0, 0.17 - 0.06 * p.length)), size, rng.choice(("rock", "rock", "rock_brown")))
    s.finish("rock", coll, M, sharp_angle=12.0)
