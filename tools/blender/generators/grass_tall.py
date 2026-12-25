"""Clump of tall grass gone to seed, about 1 m high.

Origin on the ground in the middle. No front; turn copies at random.
"""

import logistically_flora as flora
from logistically_sculpt import Sculpt, polar

KEY = "grass_tall"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    flora.blades(s, rng, "grass", 12, 0.2, 0.7, 0.11, lean=0.5)
    # Stalks with feathery heads: a thin blade, then a broad one at its top.
    for k in range(8):
        a = k * 137.5
        foot, tip = polar(0.15, a, -0.03), polar(rng.uniform(0.2, 0.42), a, rng.uniform(0.75, 0.95))
        s.blade("grass_dry", foot, tip, 0.045)
        d = (tip - foot).normalized()
        s.blade("grass_dry", tip - d * 0.16, tip + d * 0.14 + polar(0.05, a), 0.12, bend=0.02)
    s.finish("grass", coll, M)
