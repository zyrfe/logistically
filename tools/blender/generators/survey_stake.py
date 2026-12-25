"""Surveyor's stake with a red flag, about 1.4 m high, stouter than life so that it shows from
a distance.

Origin on the ground at the stake.
"""

from logistically_sculpt import Sculpt

KEY = "survey_stake"
CLASS = "Prop"


def build(coll, M):
    s = Sculpt()
    s.box("signal_white", (0, 0, 0.6), (0.085, 0.085, 1.6))
    s.sheet("flag_red", [(0.03, 0, 1.38), (0.03, 0, 0.98), (0.34, 0.06, 0.96), (0.34, 0.06, 1.35)])
    s.sheet("flag_red", [(0.34, 0.06, 1.35), (0.34, 0.06, 0.96), (0.62, -0.03, 1.0), (0.5, 0.0, 1.16), (0.62, -0.03, 1.31)])
    s.finish("stake", coll, M)
