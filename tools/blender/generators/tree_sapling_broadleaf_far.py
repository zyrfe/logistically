"""`tree_sapling_broadleaf` for forest seen from far off: the same height, spread and colours in a few
triangles, measured from the full tree (see `far` in `logistically_flora.py`).

Origin on the ground at the trunk, like the full tree, so one can replace the other.
"""

import logistically_flora as flora

KEY = "tree_sapling_broadleaf_far"
CLASS = "Prop"


def build(coll, M):
    flora.far("tree_sapling_broadleaf", coll, M)
