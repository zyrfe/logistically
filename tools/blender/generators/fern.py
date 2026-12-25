"""Fern, about 0.6 m high and 1.3 m across: arching fronds from one crown. One material.

Origin on the ground in the middle. No front; turn copies at random.
"""

import logistically_flora as flora
from logistically_sculpt import Sculpt, polar

KEY = "fern"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    for k in range(9):
        a = 40 * k + rng.uniform(-12, 12)
        r, h = (rng.uniform(0.55, 0.72), rng.uniform(0.1, 0.22)) if k % 3 else (rng.uniform(0.32, 0.42), rng.uniform(0.45, 0.55))
        s.blade("fern", polar(0.05, a, -0.02), polar(r, a, h), 0.25, bend=rng.uniform(0.2, 0.28))
    s.finish("fern", coll, M)
