"""Small broadleaf tree or sapling (a box elder, willow or young oak), about 6 m: a
slim trunk and one rounded crown, lighter green than the big shade tree.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import random

from logistically_blender import Part
from logistically_build import blob

KEY = "tree_broadleaf_small"
CLASS = "Prop"


def build(coll, M):
    rng = random.Random(23)
    p = Part("tree")
    p.lathe(M["bark"], "Z", (0.0, 0.0, 0.0), [(0.0, 0.0), (0.22, 0.0), (0.14, 2.8), (0.0, 3.4)], 5)
    blob(p, M["foliage_light"], (0.0, 0.0, 4.3), 2.0, 1.85, 1.75, rng, segments=7, rings=3, jitter=0.14)
    blob(p, M["foliage_light"], (0.9, 0.5, 3.6), 1.1, 1.0, 0.9, rng, segments=6, rings=2, jitter=0.1)
    p.finish(coll)
