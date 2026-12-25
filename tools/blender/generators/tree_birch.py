"""Birch, about 11 m: two pale stems and thin, airy, yellow-green foliage.
Described in `logistically_flora.py`, which also makes `tree_birch_felled` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_birch"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_birch", coll, M)
