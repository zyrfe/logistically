"""One-horse tip cart, loaded with earth: a deep box on two wheels between shafts, the horse
facing the way it travels, +Y. About 4.4 m over all.

Origin on the ground in the middle of the whole outfit; the axle is 1.2 m behind it.
"""

import logistically_site as site
from logistically_blender import Part

KEY = "dump_cart"
CLASS = "Prop"


AXLE, FLOOR = -1.2, 0.95


def build(coll, M):
    p = Part("cart")
    wood, dark = M["weathered"], M["timber"]
    for x in (-0.78, 0.78):
        site.wheel(p, M, x, AXLE, 0.68)
    p.block(dark, -0.78, 0.78, AXLE - 0.06, AXLE + 0.06, 0.62, 0.74)
    # Box, open at the top, and its load.
    y0, y1, hw = AXLE - 0.8, AXLE + 0.75, 0.6
    p.block(wood, -hw, hw, y0, y1, FLOOR - 0.2, FLOOR + 0.45)
    p.loft(M["earth"], [[(-hw + 0.03, y0 + 0.03, FLOOR + 0.45), (hw - 0.03, y0 + 0.03, FLOOR + 0.45),
                         (hw - 0.03, y1 - 0.03, FLOOR + 0.45), (-hw + 0.03, y1 - 0.03, FLOOR + 0.45)],
                        [(-0.2, AXLE - 0.35, FLOOR + 0.78), (0.3, AXLE - 0.2, FLOOR + 0.72), (0.2, AXLE + 0.35, FLOOR + 0.75),
                         (-0.25, AXLE + 0.25, FLOOR + 0.8)]], cap_start=False)
    for y in (y0 - 0.02, y1 + 0.02):
        p.block(dark, -hw - 0.03, hw + 0.03, y - 0.03, y + 0.03, FLOOR + 0.36, FLOOR + 0.5)
    for x in (-0.42, 0.42):
        p.beam(dark, (x, y0, FLOOR - 0.24), (x * 0.85, 1.45, 1.12), 0.07, 0.09)
    site.horse(p, M, 0.0, 0.85)
    p.beam(M["harness"], (-0.36, 0.95, 1.12), (0.0, 0.95, 1.63), 0.05)
    p.beam(M["harness"], (0.0, 0.95, 1.63), (0.36, 0.95, 1.12), 0.05)
    p.finish(coll)
