"""Scrub oak, about 4 m tall and 5 m across: crooked stems from one root under a low, dense
grey-green crown.
Described in `logistically_flora.py`, which also makes `tree_oak_scrub_felled` and
`tree_oak_scrub_far` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_oak_scrub"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_oak_scrub", coll, M)
