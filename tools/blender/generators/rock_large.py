"""Rock mass, about 7 m across and 3.5 m high, with fallen blocks round it: the kind of rock a
line has to blast or curve round.
Described in `logistically_rocks.py`, which makes its drilled and blasted states too.

Origin on the ground under the middle; the base goes a little below it to bed into slopes. No front; turn copies at random.
"""

import logistically_rocks as rocks

KEY = "rock_large"
CLASS = "Prop"


def build(coll, M):
    rocks.whole("rock_large", coll, M)
