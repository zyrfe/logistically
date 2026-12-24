"""Scrub bush (sage, willow or hazel), about 1.5 m high and 3 m across: three low
overlapping clumps. One material.

Origin on the ground in the middle. No front; turn copies at random.
"""

import random

from logistically_blender import Part
from logistically_build import blob

KEY = "bush"
CLASS = "Prop"


def build(coll, M):
    rng = random.Random(5)
    p = Part("bush")
    for (x, y, z, r, h) in ((0.0, 0.0, -0.05, 1.1, 1.5), (-0.9, 0.5, -0.05, 0.8, 1.05), (0.8, -0.5, -0.05, 0.75, 0.95)):
        blob(p, M["bush"], (x, y, z), r, r * 0.9, h, rng, segments=7, rings=2, jitter=0.15, flat_bottom=True)
    p.finish(coll)
