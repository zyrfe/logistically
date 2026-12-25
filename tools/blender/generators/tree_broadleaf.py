"""Shade tree (cottonwood or elm), about 12 m: a forked trunk under a tall lumpy crown.
Described in `logistically_flora.py`, which also makes `tree_broadleaf_felled` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_broadleaf"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_broadleaf", coll, M)
