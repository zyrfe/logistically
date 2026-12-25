"""Spreading oak, about 12 m tall and 13 m across, with its foliage in shelves.
Described in `logistically_flora.py`, which also makes `tree_broadleaf_wide_felled` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_broadleaf_wide"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_broadleaf_wide", coll, M)
