"""Tuft of grass, about 0.5 m high. One material.

Origin on the ground in the middle. No front; turn copies at random.
"""

import logistically_flora as flora
from logistically_sculpt import Sculpt

KEY = "grass_tuft"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    flora.blades(s, rng, "grass", 11, 0.16, 0.42, 0.11, lean=0.75)
    flora.blades(s, rng, "grass", 11, 0.12, 0.56, 0.1, lean=0.35)
    s.finish("grass", coll, M)
