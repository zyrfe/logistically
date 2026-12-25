"""Young broadleaf (box elder or willow), about 6 m, leaning a little, light green.
Described in `logistically_flora.py`, which also makes `tree_broadleaf_small_felled` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_broadleaf_small"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_broadleaf_small", coll, M)
