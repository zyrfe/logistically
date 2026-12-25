"""Dry scrub, straw-coloured, about 1 m high: a low heap with bare twigs standing out of it.

Origin on the ground in the middle. No front; turn copies at random.
"""

import logistically_flora as flora
from logistically_sculpt import Sculpt

KEY = "bush_dry"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    for x, y, r, h in ((0.0, 0.0, 0.6, 0.72), (-0.5, 0.25, 0.42, 0.45), (0.45, -0.25, 0.4, 0.5)):
        s.dome("scrub_dry", (x, y, -0.04), (r, r * 0.9, h), rng, 5, jitter=0.28)
    s.paint(rng, "scrub_dry", "scrub_dry_dark", threshold=0.45)
    flora.blades(s, rng, "scrub_dry_dark", 10, 0.5, 1.1, 0.06, lean=0.55)
    flora.blades(s, rng, "scrub_dry", 12, 0.6, 1.0, 0.07, lean=0.7)
    s.finish("bush", coll, M)
