"""Stump of a big tree, cut about 1.1 m across and 0.8 m high, with a wide flare of roots.

Origin on the ground at the stump's centre. No front; turn copies at random.
"""

from mathutils import Vector

import logistically_flora as flora
from logistically_sculpt import Sculpt, Solid, polar

KEY = "stump_large"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    n = 12
    # Alternate points run out along the roots and in between them.
    out = [rng.uniform(1.15, 1.6) if k % 2 == 0 else rng.uniform(0.66, 0.76) for k in range(n)]
    lean = [rng.uniform(-0.1, 0.1) for _ in range(n)]
    rings = []
    for z, f in ((-0.1, 1.0), (0.22, 0.3), (0.8, 0.0)):
        ring = []
        for k in range(n):
            r = (0.55 if z > 0.5 else 0.62) + (out[k] - 0.62) * f
            ring.append(polar(r, 360 * (k + lean[k] * f) / n, z + (0.03 * (k % 3) if z > 0.5 else 0.0)))
        rings.append(ring)
    verts = [v for r in rings for v in r] + [Vector((0.05, 0, 0.84))]
    faces, mats = [], []
    for i in range(2):
        for k in range(n):
            j = (k + 1) % n
            faces.append((i * n + k, i * n + j, i * n + n + j, i * n + n + k))
            mats.append("bark")
    for k in range(n):
        faces.append((2 * n + k, 2 * n + (k + 1) % n, 3 * n))
        mats.append("log_end")
    s.add(Solid(verts, faces, mats, "stump"))
    # The torn hinge the tree broke from, and a chip or two.
    s.sheet("log_end", [(-0.4, 0.2, 0.8), (0.35, 0.28, 0.8), (0.2, 0.3, 1.02), (-0.05, 0.27, 0.93), (-0.2, 0.26, 1.08)])
    s.sheet("log_end", [(0.9, 0.55, 0.03), (1.15, 0.6, 0.03), (1.0, 0.75, 0.05)])
    s.sheet("log_end", [(-0.8, 0.8, 0.03), (-0.6, 0.95, 0.04), (-0.85, 1.0, 0.03)])
    s.finish("stump", coll, M, sharp_angle=30.0)
