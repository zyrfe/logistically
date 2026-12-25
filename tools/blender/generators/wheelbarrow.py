"""Navvy's wooden wheelbarrow, loaded with earth: 1.7 m long, standing on its legs, wheel to
the front (+Y).

Origin on the ground in the middle.
"""

from mathutils import Vector

import logistically_flora as flora
from logistically_sculpt import Sculpt

KEY = "wheelbarrow"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    s = Sculpt()
    wood = "plank_light"
    s.tube("iron", [(-0.04, 0.62, 0.22), (0.04, 0.62, 0.22)], [0.22, 0.22], 9, "timber", "timber")
    for x in (-1, 1):
        # Shafts run from the axle back to the handles.
        s.tube(wood, [(x * 0.1, 0.66, 0.22), (x * 0.3, -0.92, 0.6)], [0.035, 0.03], 4, wood, wood, phase=0.785)
        s.tube(wood, [(x * 0.23, -0.32, 0.45), (x * 0.27, -0.42, 0.0)], [0.035, 0.03], 4, phase=0.785)
    # The tray: four flared boards on a floor.
    low = [Vector(p) for p in ((-0.2, -0.38, 0.47), (0.2, -0.38, 0.47), (0.17, 0.36, 0.33), (-0.17, 0.36, 0.33))]
    high = [Vector(p) for p in ((-0.36, -0.5, 0.74), (0.36, -0.5, 0.74), (0.32, 0.56, 0.68), (-0.32, 0.56, 0.68))]
    s.sheet(wood, low)
    for k in range(4):
        n = (k + 1) % 4
        s.sheet(wood, [low[k], low[n], high[n], high[k]])
    s.dome("earth", (0, 0.03, 0.64), (0.36, 0.5, 0.24), rng, 7, jitter=0.06)
    s.finish("barrow", coll, M)
