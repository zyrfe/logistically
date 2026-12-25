"""Young broadleaf tree, about 3 m.
Described in `logistically_flora.py`, which also makes `tree_sapling_broadleaf_felled` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_sapling_broadleaf"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_sapling_broadleaf", coll, M)
