"""Broadleaf shade tree (a cottonwood or oak), about 12 m: a stout trunk forking into
two limbs under a broad, lumpy crown of four overlapping masses.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import random

from logistically_blender import Part
from logistically_build import blob

KEY = "tree_broadleaf"
CLASS = "Prop"


def build(coll, M):
    rng = random.Random(11)
    p = Part("tree")
    bark, f = M["bark"], M["foliage"]
    p.lathe(bark, "Z", (0.0, 0.0, 0.0), [(0.0, 0.0), (0.55, 0.0), (0.38, 0.8), (0.32, 4.2), (0.0, 4.6)], 6)
    p.beam(bark, (0.0, 0.0, 3.8), (-1.6, 0.6, 7.0), 0.3)
    p.beam(bark, (0.0, 0.0, 3.8), (1.5, -0.5, 7.3), 0.3)
    for (x, y, z, r, h) in ((0.0, 0.0, 9.0, 3.6, 2.6), (-2.6, 1.0, 7.4, 2.6, 2.0), (2.5, -0.9, 7.6, 2.7, 2.1),
                            (0.4, 2.2, 7.0, 2.2, 1.8)):
        blob(p, f, (x, y, z), r, r * 0.95, h, rng, segments=7, rings=3, jitter=0.12)
    p.finish(coll)
