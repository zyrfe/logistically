"""Longleaf pine, about 30 m: a long straight bare trunk under a small open crown of tufts.
Described in `logistically_flora.py`, which also makes `tree_pine_tall_felled` and
`tree_pine_tall_far` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_pine_tall"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_pine_tall", coll, M)
