"""Cabbage palm, about 8 m: a straight rough trunk with a round head of fan leaves and the
dead ones hanging under it.
Described in `logistically_flora.py`, which also makes `tree_palmetto_felled` and
`tree_palmetto_far` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_palmetto"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_palmetto", coll, M)
