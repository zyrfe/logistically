"""`tree_sapling_broadleaf` cut down: its stump, with the pale saw cut on top, and the whole tree lying
along +Y from it, the underside of the crown crushed on the ground. Built from the same
description as the standing tree (see `logistically_flora.py`).

Origin on the ground at the stump, so it can replace the standing tree where it stood.
"""

import logistically_flora as flora

KEY = "tree_sapling_broadleaf_felled"
CLASS = "Prop"


def build(coll, M):
    flora.felled("tree_sapling_broadleaf", coll, M)
