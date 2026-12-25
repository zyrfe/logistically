"""Rounded shore stones over a patch about 2 m across. One material a tone.

Origin on the ground in the middle. No front; turn copies at random.
"""

import math

from logistically_flora import seeded
from logistically_sculpt import Sculpt, polar

KEY = "pebbles"
CLASS = "Prop"


def build(coll, M):
    rng = seeded(KEY)
    s = Sculpt()
    for k in range(13):
        p = polar(0.95 * math.sqrt((k + 0.4) / 13), k * 137.5 + rng.uniform(-25, 25))
        r = rng.uniform(0.09, 0.2)
        g = s.gem(rng.choice(("rock", "rock_light")), (p.x, p.y, 0.01), (r, r * rng.uniform(0.65, 0.9), r * 0.6), rng, 5, 0.12)
        g.keep(lambda f: g.normal(f).z > 0)
    s.finish("pebbles", coll, M, sharp_angle=80.0)
