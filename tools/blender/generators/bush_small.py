"""Low bush, about 0.8 m high and 1.3 m across, in two greens.

Origin on the ground in the middle. No front; turn copies at random.
"""

import logistically_flora as flora

KEY = "bush_small"
CLASS = "Prop"


def build(coll, M):
    flora.shrub(KEY, coll, M, (0.68, 0.6, 0.8), 6, 0.34, "bush", "bush_dark", sprigs=8)
