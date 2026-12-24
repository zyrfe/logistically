"""Stone culvert mouth where an embankment crosses a stream: a masonry headwall with
an arched opening and a voussoir ring, splayed wing walls, a coping, and a paved apron
with the stream running out over it.

The open end faces +Y, out of the embankment, which lies behind at -Y. Origin at
ground level on the stream bed in the middle of the opening, at the headwall's face.
The headwall is 3.6 m high: the embankment's slope should meet its top (`top`,
centre of the coping). Use one at each end of an embankment, the other turned 180
degrees; the barrel between them is hidden by the fill.
"""

import math

from logistically_blender import Part, empty

KEY = "culvert"
CLASS = "Structure"

HW = 3.6  # half width of the headwall
TOP = 3.6
R = 1.0  # opening radius
SPRING = 1.0
DEPTH = 0.8


def arch_hole(r, spring, outer_half, top, steps=8):
    """A wall face with a round-headed opening, as a polygon in (x, z) above spring."""
    pts = [(-outer_half, spring), (-outer_half, top), (outer_half, top), (outer_half, spring)]
    pts += [(r * math.cos(math.pi * k / steps), spring + r * math.sin(math.pi * k / steps)) for k in range(steps + 1)]
    return pts


def build(coll, M):
    p = Part("culvert")
    stone, dark = M["stone"], M["doorway"]
    # Headwall: two piers either side of the opening, and the arched spandrel above.
    for s in (1, -1):
        p.block(stone, *sorted((s * R, s * HW)), -DEPTH, 0.0, -0.3, SPRING)
    p.prism(stone, "Y", arch_hole(R, SPRING, HW, TOP), -DEPTH, 0.0)
    ring = [(R * 1.35 * math.cos(math.pi * k / 8), SPRING + R * 1.35 * math.sin(math.pi * k / 8)) for k in range(9)]
    ring += [(R * math.cos(math.pi * k / 8), SPRING + R * math.sin(math.pi * k / 8)) for k in range(8, -1, -1)]
    p.prism(M["rock"], "Y", ring, 0.0, 0.06)
    p.block(stone, -HW - 0.15, HW + 0.15, -DEPTH - 0.1, 0.15, TOP, TOP + 0.25)
    # The dark barrel inside the opening.
    p.prism(dark, "Y", [(-R, -0.3), (R, -0.3)] + [(R * math.cos(math.pi * k / 8), SPRING + R * math.sin(math.pi * k / 8))
                                                 for k in range(9)], -DEPTH - 0.4, -0.5)
    # Wing walls splaying out downstream, their tops falling with the embankment.
    for s in (1, -1):
        a = (s * HW, 0.0)
        b = (s * (HW + 2.6), 2.6)
        t = 0.6
        ring_a = [(a[0], a[1], -0.3), (a[0] - s * t, a[1], -0.3), (a[0] - s * t, a[1], TOP), (a[0], a[1], TOP)]
        ring_b = [(b[0], b[1], -0.3), (b[0] - s * t, b[1] - t * 0.3, -0.3), (b[0] - s * t, b[1] - t * 0.3, 0.6),
                  (b[0], b[1], 0.6)]
        p.loft(stone, [ring_a, ring_b])
    # Apron and the stream across it.
    p.block(M["rock"], -R - 0.6, R + 0.6, 0.0, 2.6, -0.3, 0.05)
    p.block(M["water"], -R + 0.15, R - 0.15, -0.5, 3.4, 0.05, 0.1)
    obj = p.finish(coll)
    empty("top", (0.0, -DEPTH / 2, TOP + 0.25), coll, parent=obj, size=0.5)
