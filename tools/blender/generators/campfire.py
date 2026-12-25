"""Camp fire in a ring of stones with a kettle hung over it from a tripod, about 1.4 m across.

Origin on the ground in the middle.
"""

from mathutils import Vector

import logistically_flora as flora
from logistically_rocks import stone
from logistically_sculpt import Sculpt, polar

KEY = "campfire"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    s.sheet("soot", [polar(0.55, a, 0.02) for a in range(0, 360, 60)])
    for k in range(8):
        stone(s, rng, polar(0.58, 45 * k + rng.uniform(-6, 6)), rng.uniform(0.12, 0.16), "rock")
    for k in range(4):
        a = 90 * k + 20
        s.tube("bark", [polar(0.45, a, 0.06), polar(0.05, a + 180, 0.26)], [0.055, 0.045], 4, start="bark")
    for x, y, r, h in ((0, 0, 0.17, 0.55), (0.12, 0.06, 0.1, 0.36), (-0.1, 0.07, 0.1, 0.4)):
        s.tube("flame", [(x, y, 0.1), (x, y, 0.1 + h * 0.35), (x + 0.03, y, 0.1 + h)], [r * 0.6, r, 0.0], 5)
    top = Vector((0, 0, 1.45))
    for a in (80, 200, 320):
        s.tube("bark", [polar(0.68, a, -0.02), top + polar(0.06, a + 180, 0.1)], [0.028, 0.022], 3)
    s.tube("soot", [top, (0, 0, 0.98)], [0.012, 0.012], 3)
    s.tube("soot", [(0, 0, 0.72), (0, 0, 0.82), (0, 0, 0.97)], [0.11, 0.16, 0.12], 7, "soot", "soot")
    s.finish("fire", coll, M, sharp_angle=40.0)
