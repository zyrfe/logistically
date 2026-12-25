"""A patch of purple wildflowers (lupins or asters), about 1.2 m across and 0.4 m high.

Origin on the ground in the middle. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "flowers_purple"
CLASS = "Prop"


def build(coll, M):
    flora.flowers(KEY, coll, M, "blossom_purple", height=0.55)
