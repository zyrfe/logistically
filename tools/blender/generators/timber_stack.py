"""Sawn bridge timbers, 6 m long (along Y), piled on bearers with laths between, about 1.7 m
wide and 1.2 m high.

Origin on the ground in the middle.
"""

import logistically_flora as flora
from logistically_sculpt import Sculpt

KEY = "timber_stack"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    z = 0.0
    for n in (5, 5, 4):
        for y in (-2.0, 2.0):
            s.box("timber", (0, y, z + 0.05), (1.75, 0.14, 0.1 if z else 0.16))
        z += 0.1
        for k in range(n):
            x = (k - 2) * 0.34 + rng.uniform(-0.01, 0.01)
            t = s.box("plank_light", (x, rng.uniform(-0.12, 0.12), z + 0.145), (0.3, 6.0 * rng.uniform(0.96, 1.0), 0.29))
            t.mats = ["log_end" if abs(t.normal(f).y) > 0.5 else "plank_light" for f in t.faces]
        z += 0.29
    s.finish("timber", coll, M)
