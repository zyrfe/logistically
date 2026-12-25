"""Powder magazine: a small stone hut banked with earth on three sides under a turf roof, with a
heavy door and red warning boards. About 5 m across and 2.7 m high.

Origin on the ground in the middle; the door faces +Y.
"""

from mathutils import Vector

import logistically_flora as flora
from logistically_blender import Part
from logistically_sculpt import Sculpt, Solid

KEY = "powder_magazine"
CLASS = "Prop"


def build(coll, M):
    rng = flora.seeded(KEY)
    p = Part("magazine")
    p.block(M["stone"], -1.35, 1.35, -1.4, 1.5, -0.1, 1.95)
    p.prism(M["stone"], "Y", [(-1.35, 1.95), (1.35, 1.95), (0.0, 2.5)], 1.2, 1.5)
    # Turf roof, and banks sloping away from the walls at the sides and the back.
    p.prism(M["grass"], "Y", [(-1.6, 1.86), (0.0, 2.52), (1.6, 1.86), (1.6, 2.04), (0.0, 2.74), (-1.6, 2.04)], -1.6, 1.68)
    foot, head = [], []
    for x, y, u, v in ((1.35, 1.35, 1.75, 1.75), (1.35, 0.4, 2.55, 0.9), (1.35, -1.0, 2.6, -1.6), (0.9, -1.4, 1.5, -2.7), (-0.9, -1.4, -1.4, -2.75),
                       (-1.35, -1.0, -2.65, -1.5), (-1.35, 0.4, -2.5, 0.8), (-1.35, 1.35, -1.8, 1.75)):
        head.append((x, y, rng.uniform(1.4, 1.65) if abs(y - 1.35) > 0.01 else 0.75))
        foot.append((u, v, -0.08))
    shoulder = [((a[0] * 0.55 + b[0] * 0.45), (a[1] * 0.55 + b[1] * 0.45), a[2] * rng.uniform(0.75, 0.9)) for a, b in zip(head, foot)]
    s = Sculpt()
    n = len(foot)
    faces, mats = [], []
    for lo, hi, mat in ((0, n, "earth"), (n, 2 * n, "grass")):
        for k in range(n - 1):
            faces.append((lo + k + 1, lo + k, hi + k, hi + k + 1))
            mats.append("grass" if mat == "grass" or rng.random() < 0.55 else "earth")
    s.add(Solid(foot + shoulder + head, faces, mats, "bank").orient(Vector((0, 0, -1))))
    s.finish("bank", coll, M)
    # Door, its iron straps, and the red boards.
    p.block(M["timber"], -0.5, 0.5, 1.5, 1.56, 0.0, 1.7)
    for z in (0.4, 1.25):
        p.block(M["iron"], -0.5, 0.42, 1.56, 1.59, z, z + 0.09)
    p.block(M["flag_red"], -0.7, 0.7, 1.68, 1.74, 1.8, 2.25)
    p.block(M["timber"], 1.95, 2.05, 2.15, 2.25, -0.1, 1.5)
    p.block(M["flag_red"], 1.6, 2.4, 2.25, 2.3, 0.95, 1.5)
    p.finish(coll)
