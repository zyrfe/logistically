"""Plain post-and-rail fence, 10 m: split posts every 2.5 m and three rails between
them, the kind that kept stock off the line.

Tileable: the fence runs along Blender Y (its manifest length, exactly 10 m) with
flat ends; posts repeat at 2.5 m, inset 1.25 m from each end, and the rails run the
full length, so copies placed end to end every 10 m make one fence. Origin at ground
level on the fence line, in the middle. 1.3 m high. Has no front: it reads the same
from both sides. Scale along Y to fill a short gap.
"""

from logistically_blender import Part

KEY = "fence_segment"
CLASS = "Prop"

LENGTH = 10.0
PITCH = 2.5
HEIGHT = 1.3
RAILS = (0.45, 0.85, 1.2)


def build(coll, M):
    p = Part("fence")
    h = LENGTH / 2
    wood = M["weathered"]
    y = -h + PITCH / 2
    while y < h:
        p.block(wood, -0.07, 0.07, y - 0.07, y + 0.07, -0.1, HEIGHT)
        y += PITCH
    for z in RAILS:
        p.block(wood, 0.07, 0.12, -h, h, z - 0.08, z + 0.04)
    p.finish(coll)
