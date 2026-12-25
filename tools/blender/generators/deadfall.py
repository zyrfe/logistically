"""Deadfall: a tangle of grey dead branches about 3.5 m across and 1 m high.

Origin on the ground in the middle. No front; turn copies at random.
"""

from mathutils import Vector

import logistically_flora as flora
from logistically_sculpt import Sculpt, polar

KEY = "deadfall"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    for a, off, long, r, z in ((10, 0.2, 3.6, 0.13, 0.12), (75, -0.3, 3.0, 0.1, 0.3), (130, 0.35, 3.2, 0.11, 0.25), (165, -0.5, 2.4, 0.08, 0.5)):
        side, d = polar(off, a + 90), polar(long / 2, a)
        grey = "weathered" if rng.random() < 0.6 else "weathered_dark"
        a0, a1 = side - d + Vector((0, 0, z)), side + d + Vector((0, 0, z + rng.uniform(0.1, 0.45)))
        bow = (a0 + a1) / 2 + Vector((0, 0, rng.uniform(0.08, 0.2)))
        s.tube(grey, [a0, bow, a1], [r, r * 0.8, r * 0.25], 4, end=grey, start=grey)
        for t in (0.35, 0.6, 0.8):
            p = a0.lerp(a1, t) + Vector((0, 0, 0.06))
            q = p + polar(rng.uniform(0.5, 0.95), a + rng.choice((-1, 1)) * rng.uniform(30, 60), rng.uniform(0.15, 0.65))
            s.tube(rng.choice(("weathered", "weathered_dark")), [p, q], [r * 0.5, 0.0], 3)
    s.finish("deadfall", coll, M, sharp_angle=40.0)
