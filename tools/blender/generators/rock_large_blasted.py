"""`rock_large` shattered: a low, wide spread of broken blocks on scorched ground, with a few big
pieces thrown clear.

Same origin and heading as `rock_large`, which it replaces.
"""

import logistically_rocks as rocks

KEY = "rock_large_blasted"
CLASS = "Prop"


def build(coll, M):
    rocks.blasted("rock_large", coll, M)
