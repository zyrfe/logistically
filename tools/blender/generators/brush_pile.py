"""A heap of slash from felled trees: limbs thrown together over dying foliage, about 3 m across
and 1.2 m high.

Origin on the ground in the middle. No front; turn copies at random.
"""

import logistically_flora as flora
from logistically_sculpt import Sculpt, polar

KEY = "brush_pile"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    for x, y, r, h in ((0.0, 0.0, 1.05, 0.95), (0.75, 0.4, 0.65, 0.6), (-0.7, -0.35, 0.75, 0.65), (-0.35, 0.75, 0.6, 0.5), (0.4, -0.75, 0.55, 0.45)):
        s.dome("foliage_dead", (x, y, -0.04), (r, r * 0.9, h), rng, 7, jitter=0.28, shoulder=0.7)
    s.paint(rng, "foliage_dead", "foliage_oak_dark", threshold=0.62, noise=0.3)
    for k in range(20):
        a = k * 137.5
        r = rng.uniform(0.95, 1.6)
        foot = polar(r, a, rng.uniform(0.0, 0.15))
        tip = polar(rng.uniform(0.3, 1.1), a + 180 + rng.uniform(-50, 50), rng.uniform(0.6, 1.3))
        s.tube("bark", [foot, tip], [rng.uniform(0.045, 0.085), 0.02], 3)
    s.finish("brush", coll, M)
