"""Flowering bush, about 1.1 m high and 1.9 m across: green, flecked with pale blossom.

Origin on the ground in the middle. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "bush_flowering"
CLASS = "Prop"


def build(coll, M):
    flora.shrub(KEY, coll, M, (1.0, 0.9, 1.1), 7, 0.48, "foliage_light", "foliage_light", sprigs=5,
                specks=("blossom_pale", 34, 0.085))
