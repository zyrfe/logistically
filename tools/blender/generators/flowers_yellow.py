"""A patch of yellow wildflowers (goldenrod or buttercups), about 1.2 m across and 0.4 m high.

Origin on the ground in the middle. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "flowers_yellow"
CLASS = "Prop"


def build(coll, M):
    flora.flowers(KEY, coll, M, "blossom_yellow")
