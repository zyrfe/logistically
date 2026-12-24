"""Town well: a round stone curb, two timber posts carrying a windlass with its crank
and a small shingled roof, and a bucket hanging over the shaft.

Front (+Y) is the side with the crank's handle. Origin at ground level on the shaft's
axis. `bucket` marks the bucket's bottom, for drawing water.
"""

from logistically_blender import Part, empty
from logistically_build import gable_roof

KEY = "well"
CLASS = "Prop"


def build(coll, M):
    p = Part("well")
    stone, timber = M["stone"], M["timber"]
    p.lathe(stone, "Z", (0.0, 0.0, 0.0),
            [(0.0, -0.05), (0.85, -0.05), (0.85, 0.75), (0.68, 0.8), (0.68, 0.55), (0.0, 0.55)], 10)
    # The dark of the shaft, just above the curb's hidden floor.
    p.lathe(M["doorway"], "Z", (0.0, 0.0, 0.0), [(0.67, 0.57), (0.0, 0.57)], 10)
    for x in (-0.78, 0.78):
        p.block(timber, x - 0.07, x + 0.07, -0.07, 0.07, 0.5, 2.25)
    p.cylinder(M["wood"], "X", (0.0, 0.0, 1.75), 0.09, 1.56, 6)
    p.beam(M["iron"], (0.85, 0.0, 1.75), (0.95, 0.0, 1.75), 0.04)
    p.beam(M["iron"], (0.95, 0.0, 1.75), (0.95, 0.3, 1.75), 0.04)
    p.beam(M["iron"], (0.95, 0.3, 1.75), (1.12, 0.3, 1.75), 0.05)
    p.beam(M["rope"], (0.0, 0.0, 1.66), (0.0, 0.0, 1.2), 0.025)
    p.lathe(M["tank_wood"], "Z", (0.0, 0.0, 0.85), [(0.0, 0.0), (0.15, 0.0), (0.18, 0.35), (0.0, 0.35)], 8)
    gable_roof(p, M["shingle"], "X", -0.95, 0.95, -0.55, 0.55, 2.2, 2.65, overhang=0.15, t=0.06)
    obj = p.finish(coll)
    empty("bucket", (0.0, 0.0, 0.85), coll, parent=obj, size=0.2)
