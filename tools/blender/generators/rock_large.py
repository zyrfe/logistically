"""Rock outcrop, about 7 m across and 3.5 m high: a big weathered mass with two
smaller boulders against it, the kind of rock a line has to blast or curve round.
One material.

Origin on the ground under the middle; the base sinks a little below it to bed into slopes. No front; turn copies at random.
"""

import random

from logistically_blender import Part
from logistically_build import blob

KEY = "rock_large"
CLASS = "Prop"


def build(coll, M):
    rng = random.Random(17)
    p = Part("rock")
    for (x, y, rx, ry, h) in ((0.0, 0.0, 3.0, 2.4, 3.8), (2.6, 1.3, 1.5, 1.3, 1.6), (-2.4, -1.4, 1.4, 1.2, 1.2)):
        blob(p, M["rock"], (x, y, -0.25), rx, ry, h, rng, segments=8, rings=3, jitter=0.2, flat_bottom=True)
    p.finish(coll)
