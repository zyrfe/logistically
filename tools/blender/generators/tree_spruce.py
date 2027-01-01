"""Boreal spruce, about 18 m: a narrow dark spire of short boughs, ragged at the top.
Described in `logistically_flora.py`, which also makes `tree_spruce_felled` and
`tree_spruce_far` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_spruce"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_spruce", coll, M)
