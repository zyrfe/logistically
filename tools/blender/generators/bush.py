"""Scrub bush (sage, willow or hazel), about 1.5 m high and 3 m across: lumpy overlapping
mounds in two greens.

Origin on the ground in the middle. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "bush"
CLASS = "Prop"


def build(coll, M):
    flora.shrub(KEY, coll, M, (1.5, 1.3, 1.25), 12, 0.58, "foliage_light", "bush_dark", sprigs=14)
