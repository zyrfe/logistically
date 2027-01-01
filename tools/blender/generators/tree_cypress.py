"""Bald cypress of the southern swamps, about 28 m: a flared, buttressed foot with knees
round it, and a flat spreading top hung with grey moss.
Described in `logistically_flora.py`, which also makes `tree_cypress_felled` and
`tree_cypress_far` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_cypress"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_cypress", coll, M)
