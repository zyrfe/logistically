"""Dead standing tree, about 9 m: a grey trunk snapped off short, with broken limbs.
Described in `logistically_flora.py`, which also makes `tree_snag_felled` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_snag"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_snag", coll, M)
