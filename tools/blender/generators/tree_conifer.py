"""Spruce, about 13 m: ragged drooping boughs almost to the ground.
Described in `logistically_flora.py`, which also makes `tree_conifer_felled` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_conifer"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_conifer", coll, M)
