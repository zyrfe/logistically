"""Old fir, about 21 m: a long bare trunk with dead stubs, then a narrow broken crown.
Described in `logistically_flora.py`, which also makes `tree_conifer_tall_felled` from it.

Origin on the ground at the trunk. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "tree_conifer_tall"
CLASS = "Prop"


def build(coll, M):
    flora.standing("tree_conifer_tall", coll, M)
