"""Stone tunnel portal for a single track: a battered ashlar face with a round-headed
opening, a voussoir ring and keystone, a coping, wing walls splaying out from the
hillside, and the first 10 m of a dark lined bore behind.

Origin on the track centreline at top of rail, in the plane of the portal's face; +Y
points out of the hill and the bore runs back along -Y. The opening is 4.9 m wide with
its crown 6.65 m above top of rail, clear of everything in the manifest. The masonry
goes down to 0.6 m below top of rail. The hill's surface should meet the coping (8.8 m
up) and run back from it, and the wing walls' sloping tops.
"""

import math

from logistically_blender import Part

KEY = "tunnel_portal"
CLASS = "Structure"

R = 2.45
SPRING = 4.2
HW = 5.6
TOP = 8.5
FOOT = -0.6
THICK = 1.4
BORE = 10.0


def arc(r, steps=10):
    return [(r * math.cos(math.pi * k / steps), SPRING + r * math.sin(math.pi * k / steps)) for k in range(steps + 1)]


def build(coll, M):
    p = Part("portal")
    stone, dressed, dark = M["stone"], M["rock"], M["soot"]
    # Face: piers and the spandrel round the arch.
    for s in (1, -1):
        p.block(stone, *sorted((s * R, s * HW)), -THICK, 0.0, FOOT, SPRING)
    face = [(-HW, SPRING), (-HW, TOP), (HW, TOP), (HW, SPRING)] + arc(R)
    p.prism(stone, "Y", face, -THICK, 0.0)
    # Voussoir ring and keystone, standing proud of the face.
    ring = arc(R + 0.55) + list(reversed(arc(R)))
    p.prism(dressed, "Y", ring, 0.0, 0.12)
    p.prism(dressed, "Y", [(-0.35, SPRING + R - 0.05), (0.35, SPRING + R - 0.05), (0.45, SPRING + R + 0.75),
                           (-0.45, SPRING + R + 0.75)], 0.0, 0.2)
    # Pilasters at the sides of the face, string course and coping.
    for s in (1, -1):
        p.block(dressed, *sorted((s * (HW - 0.7), s * HW)), 0.0, 0.18, FOOT, TOP)
    p.block(dressed, -HW, HW, 0.0, 0.15, SPRING + R + 0.9, SPRING + R + 1.1)
    p.block(dressed, -HW - 0.2, HW + 0.2, -THICK - 0.2, 0.3, TOP, TOP + 0.3)
    # Lined bore: a dark U-shaped shell, closed far back so nothing shows through.
    outer = arc(R + 0.4)
    inner = arc(R)
    shell = [(-R - 0.4, FOOT)] + list(reversed(outer)) + [(R + 0.4, FOOT), (R, FOOT)] + inner + [(-R, FOOT)]
    p.prism(dark, "Y", shell, -BORE, -THICK + 0.01)
    p.prism(dark, "Y", [(-R, FOOT), (R, FOOT)] + arc(R), -BORE - 0.2, -BORE + 0.1)
    # Wing walls holding back the hillside either side.
    for s in (1, -1):
        a, b = (s * HW, 0.0), (s * (HW + 4.0), 3.0)
        t = 0.8
        ring_a = [(a[0], a[1], FOOT), (a[0] - s * t, a[1] - 0.2, FOOT), (a[0] - s * t, a[1] - 0.2, TOP - 0.3),
                  (a[0], a[1], TOP - 0.3)]
        ring_b = [(b[0], b[1], FOOT), (b[0] - s * t, b[1] - 0.5, FOOT), (b[0] - s * t, b[1] - 0.5, 1.2),
                  (b[0], b[1], 1.2)]
        p.loft(stone, [ring_a, ring_b])
    p.finish(coll)
