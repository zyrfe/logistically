"""Live oak, about 15 m tall and 28 m across: huge limbs reaching out nearly level under a
dense dark crown, with moss hanging from them.
Described in `logistically_flora.py`, which also makes `tree_oak_live_felled` and
`tree_oak_live_far` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_oak_live"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_oak_live", coll, M)
