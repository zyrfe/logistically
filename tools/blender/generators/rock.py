"""Boulder, about 1.8 m across and 1 m high: an irregular, flat-bottomed lump of
weathered stone. One material.

Origin on the ground under the middle; the base sinks a little below it to bed into slopes. No front; turn copies at random.
"""

import random

from logistically_blender import Part
from logistically_build import blob

KEY = "rock"
CLASS = "Prop"


def build(coll, M):
    rng = random.Random(3)
    p = Part("rock")
    blob(p, M["rock"], (0.0, 0.0, -0.15), 1.0, 0.8, 1.15, rng, segments=7, rings=3, jitter=0.22, flat_bottom=True)
    p.finish(coll)
