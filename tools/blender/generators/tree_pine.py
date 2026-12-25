"""Pine, about 16 m: a bent reddish trunk and an open crown of flat pads of needles.
Described in `logistically_flora.py`, which also makes `tree_pine_felled` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_pine"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_pine", coll, M)
