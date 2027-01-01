"""Chaparral (manzanita, chamise), about 2 m tall and 3 m across: a dense, dull olive
evergreen shrub on reddish stems.
Described in `logistically_flora.py`, which also makes `tree_brush_felled` and
`tree_brush_far` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_brush"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_brush", coll, M)
