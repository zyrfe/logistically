"""`rock_slab` shattered: a low, wide spread of broken blocks on scorched ground, with a few big
pieces thrown clear.

Same origin and heading as `rock_slab`, which it replaces.
"""

import logistically_rocks as rocks

KEY = "rock_slab_blasted"
CLASS = "Prop"


def build(coll, M):
    rocks.blasted("rock_slab", coll, M)
