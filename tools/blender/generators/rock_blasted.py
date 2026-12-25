"""`rock` shattered: a low, wide spread of broken blocks on scorched ground, with a few big
pieces thrown clear.

Same origin and heading as `rock`, which it replaces.
"""

import logistically_rocks as rocks

KEY = "rock_blasted"
CLASS = "Prop"


def build(coll, M):
    rocks.blasted("rock", coll, M)
