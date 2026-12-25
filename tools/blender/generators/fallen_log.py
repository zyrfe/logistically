"""Old fallen log, about 5 m long (along Y), bedded in the ground and mossy on top.

Origin on the ground in the middle. No front; turn copies at random.
"""

import logistically_flora as flora
from logistically_sculpt import Sculpt

KEY = "fallen_log"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    log = s.tube("weathered_dark", [(0.1, -2.5, 0.2), (-0.05, -1.0, 0.22), (0.05, 0.8, 0.19), (-0.1, 2.5, 0.16)],
                 [0.36, 0.33, 0.29, 0.22], 7, "bark", "bark", ragged=0.18, rng=rng, phase=0.2)
    log.mats = ["moss" if log.normal(f).z > 0.55 and rng.random() < 0.8 else m for f, m in zip(log.faces, log.mats)]
    s.tube("weathered_dark", [(0.05, 0.6, 0.3), (0.55, 0.95, 0.75)], [0.09, 0.04], 4)
    s.tube("weathered_dark", [(-0.1, -0.9, 0.3), (-0.6, -0.7, 0.5)], [0.1, 0.06], 4, end="bark")
    s.dome("moss", (0.4, -1.6, -0.03), (0.4, 0.55, 0.2), rng, 5)
    s.finish("log", coll, M, sharp_angle=40.0)
