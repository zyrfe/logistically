"""New sleepers (ties) stacked crosswise to season, about 2.5 m square and 1.1 m high.

Origin on the ground in the middle.
"""

import logistically_flora as flora
from logistically_sculpt import Sculpt

KEY = "sleeper_stack"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    long, wide, high, n = 2.45, 0.24, 0.16, 5
    for layer in range(7):
        for k in range(n if layer < 6 else 3):
            at, slip = (k - (n - 1) / 2) * 0.53 + rng.uniform(-0.03, 0.03), rng.uniform(-0.07, 0.07)
            z = high * (layer + 0.5)
            along_x = layer % 2 == 0
            t = s.box("timber", (slip, at, z) if along_x else (at, slip, z), (long, wide, high) if along_x else (wide, long, high))
            t.mats = ["log_end" if abs(t.normal(f).x if along_x else t.normal(f).y) > 0.5 else "timber" for f in t.faces]
            # The beds the sleepers lie on are never seen.
            t.keep(lambda f: t.normal(f).z > -0.5)
    s.finish("stack", coll, M)
