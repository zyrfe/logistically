"""Tall pine, about 21 m: a long bare trunk with a few stubs of dead branches and an
open, ragged crown of three clumps near the top, the silhouette of a mature pine
rather than a spruce's cone.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import math
import random

from logistically_blender import Part
from logistically_build import blob

KEY = "tree_conifer_tall"
CLASS = "Prop"


def build(coll, M):
    rng = random.Random(7)
    p = Part("tree")
    bark, f = M["bark"], M["foliage_pine"]
    p.lathe(bark, "Z", (0.0, 0.0, 0.0), [(0.0, 0.0), (0.45, 0.0), (0.34, 1.0), (0.2, 17.0), (0.0, 19.5)], 6)
    for z, a in ((7.0, 0.5), (9.5, 2.6), (11.5, 4.4)):
        p.beam(bark, (0.0, 0.0, z), (1.2 * math.cos(a), 1.2 * math.sin(a), z + 0.5), 0.1)
    for (x, y, z, r, h) in ((0.2, 0.2, 18.0, 2.8, 2.0), (-1.3, -0.5, 16.2, 2.3, 1.5), (1.3, -0.8, 15.0, 2.0, 1.3), (0.3, 0.4, 19.6, 1.6, 1.1)):
        blob(p, f, (x, y, z), r, r * 0.9, h, rng, segments=7, rings=3, jitter=0.12)
    p.finish(coll)
