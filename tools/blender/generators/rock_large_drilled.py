"""`rock_large` drilled for blasting: a row of steels standing in their holes, and beside it sledges,
two powder kegs and a red warning flag. Steels and flag are oversize, to be seen from afar.

Same origin and heading as `rock_large`, which it replaces.
"""

import logistically_rocks as rocks

KEY = "rock_large_drilled"
CLASS = "Prop"


def build(coll, M):
    rocks.drilled("rock_large", coll, M)
