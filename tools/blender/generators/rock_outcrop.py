"""Bedrock breaking out of a slope, about 9 m long (along X) and 3 m high: stratified, angular
beds that step up and back. The steps face +Y, which should point downhill; the back is
meant to be sunk into the ground behind.
Described in `logistically_rocks.py`, which makes its drilled and blasted states too.

Origin on the ground under the middle; the base goes a little below it to bed into slopes.
"""

import logistically_rocks as rocks

KEY = "rock_outcrop"
CLASS = "Prop"


def build(coll, M):
    rocks.whole("rock_outcrop", coll, M)
