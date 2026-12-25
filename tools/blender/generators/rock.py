"""Boulder, about 1.8 m across and 1 m high, with a smaller one split off against it.
Described in `logistically_rocks.py`, which makes its drilled and blasted states too.

Origin on the ground under the middle; the base goes a little below it to bed into slopes. No front; turn copies at random.
"""

import logistically_rocks as rocks

KEY = "rock"
CLASS = "Prop"


def build(coll, M):
    rocks.whole("rock", coll, M)
