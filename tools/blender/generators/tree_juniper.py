"""Juniper of dry hills, about 5 m: a twisted, shreddy trunk and a dense, irregular
blue-green crown.
Described in `logistically_flora.py`, which also makes `tree_juniper_felled` and
`tree_juniper_far` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_juniper"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_juniper", coll, M)
