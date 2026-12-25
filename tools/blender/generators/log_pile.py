"""A neat stack of bucked logs, about 4 m long (along Y), 2.3 m wide and 1.2 m high, held by
four stakes, with pale cut ends.

Origin on the ground in the middle.
"""

import logistically_flora as flora
from logistically_sculpt import Sculpt

KEY = "log_pile"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    r = 0.215
    for row, n in enumerate((5, 4, 3)):
        z = r + row * r * 1.72
        for k in range(n):
            x = (k - (n - 1) / 2) * r * 2.03
            q, a, b = r * rng.uniform(0.86, 1.04), rng.uniform(1.85, 2.03), rng.uniform(1.85, 2.03)
            s.tube("bark", [(x, -a, z), (x + rng.uniform(-0.02, 0.02), b, z)], [q * 1.03, q * 0.94], 6, "log_end", "log_end",
                   phase=rng.uniform(0, 1.0))
    for x in (-1.13, 1.13):
        for y in (-1.2, 1.2):
            s.tube("bark", [(x, y, -0.1), (x * 1.02, y, 0.95)], [0.05, 0.045], 4, end="log_end")
    s.finish("logs", coll, M, sharp_angle=50.0)
