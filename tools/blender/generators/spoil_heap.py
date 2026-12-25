"""A heap of dug earth, about 3 m across and 1.2 m high, with clods and stones round its foot.

Origin on the ground in the middle; its edge goes a little below it. No front.
"""

import logistically_flora as flora
from logistically_rocks import stone
from logistically_sculpt import Sculpt, polar

KEY = "spoil_heap"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    s.dome("earth", (0.1, 0, -0.06), (1.45, 1.35, 1.25), rng, 10, jitter=0.12, shoulder=0.55)
    s.dome("earth", (-0.75, 0.4, -0.06), (0.85, 0.8, 0.75), rng, 7, jitter=0.15, shoulder=0.55)
    s.dome("earth", (0.6, -0.65, -0.06), (0.75, 0.7, 0.6), rng, 7, jitter=0.15, shoulder=0.55)
    s.paint(rng, "earth", "earth_dark", threshold=0.5, noise=0.4)
    for k in range(9):
        p = polar(rng.uniform(1.25, 1.65), 40 * k + rng.uniform(-15, 15))
        stone(s, rng, p, rng.uniform(0.09, 0.19), "earth_dark" if k % 3 else "rock")
    s.finish("heap", coll, M, sharp_angle=30.0)
