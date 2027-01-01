"""`tree_oak_scrub` cut down: the stubs of its stems, and the cut stems and leaves in a low heap
beyond them along +Y. Built from the same description as the standing one (see
`logistically_flora.py`).

Origin on the ground at the root, so it can replace the standing one where it stood.
"""

import logistically_flora as flora

KEY = "tree_oak_scrub_felled"
CLASS = "Prop"


def build(coll, M):
    flora.felled("tree_oak_scrub", coll, M)
