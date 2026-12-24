"""Tree stump left where ground was cleared, about 0.7 m high: a flared, slightly
leaning stump with the pale saw cut on top and a few roots.

Origin on the ground at the stump's centre. No front; turn copies at random.
"""

import math

from logistically_blender import Part, rot

KEY = "stump"
CLASS = "Prop"


def build(coll, M):
    p = Part("stump")
    lean = rot("X", 4.0)
    p.lathe(M["bark"], "Z", (0.0, 0.0, 0.0), [(0.0, -0.05), (0.55, -0.05), (0.42, 0.2), (0.36, 0.68), (0.0, 0.68)], 7,
            xf=lean)
    p.lathe(M["log_end"], "Z", (0.0, 0.0, 0.0), [(0.0, 0.66), (0.34, 0.66), (0.33, 0.72), (0.0, 0.73)], 7, xf=lean)
    for k in range(4):
        a = 2 * math.pi * (k + 0.3) / 4
        p.beam(M["bark"], (0.3 * math.cos(a), 0.3 * math.sin(a), 0.22), (0.85 * math.cos(a), 0.85 * math.sin(a), -0.12),
               0.16, 0.12)
    p.finish(coll)
