"""A flat, tilted ledge about 4 m long, of two beds with a broken edge.
Described in `logistically_rocks.py`, which makes its drilled and blasted states too.

Origin on the ground under the middle; the base goes a little below it to bed into slopes. No front; turn copies at random.
"""

import logistically_rocks as rocks

KEY = "rock_slab"
CLASS = "Prop"


def build(coll, M):
    rocks.whole("rock_slab", coll, M)
