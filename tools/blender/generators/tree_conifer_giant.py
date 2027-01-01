"""Redwood or old Douglas fir, about 60 m: a massive fluted red-brown trunk bare for its
lower half, then a deep narrow crown.
Described in `logistically_flora.py`, which also makes `tree_conifer_giant_felled` and
`tree_conifer_giant_far` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_conifer_giant"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_conifer_giant", coll, M)
