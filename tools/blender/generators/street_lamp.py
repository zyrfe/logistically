"""Street lamp: a square-glazed oil lantern with a pyramid cap and chimney on a turned
cast-iron post, with a ladder bar under the lantern for the lamplighter.

No particular front. Origin at ground level on the post's axis. `lamp` marks the
flame, 3.2 m up, for a point light at night.
"""

from logistically_blender import Part, empty

KEY = "street_lamp"
CLASS = "Prop"

LAMP_Z = 3.2


def build(coll, M):
    p = Part("street_lamp")
    iron = M["iron"]
    p.lathe(iron, "Z", (0.0, 0.0, 0.0),
            [(0.0, 0.0), (0.16, 0.0), (0.16, 0.12), (0.1, 0.2), (0.07, 0.6), (0.05, 0.7), (0.045, 2.9), (0.07, 2.95),
             (0.07, 3.0), (0.0, 3.0)], 8)
    p.beam(iron, (-0.3, 0.0, 2.75), (0.3, 0.0, 2.75), 0.04)
    # Lantern: frame, glass, cap and chimney.
    z0, z1 = 3.0, 3.45
    p.loft(iron, [[(-0.15, -0.15, z0), (0.15, -0.15, z0), (0.15, 0.15, z0), (-0.15, 0.15, z0)],
                  [(-0.15, -0.15, z0 + 0.04), (0.15, -0.15, z0 + 0.04), (0.15, 0.15, z0 + 0.04),
                   (-0.15, 0.15, z0 + 0.04)]])
    p.loft(M["lamp_lens"], [[(-0.15, -0.15, z0 + 0.04), (0.15, -0.15, z0 + 0.04), (0.15, 0.15, z0 + 0.04),
                             (-0.15, 0.15, z0 + 0.04)],
                            [(-0.2, -0.2, z1), (0.2, -0.2, z1), (0.2, 0.2, z1), (-0.2, 0.2, z1)]], cap_start=False)
    p.loft(iron, [[(-0.24, -0.24, z1), (0.24, -0.24, z1), (0.24, 0.24, z1), (-0.24, 0.24, z1)],
                  [(0.0, 0.0, z1 + 0.25)] * 4])
    p.cylinder(iron, "Z", (0.0, 0.0, z1 + 0.3), 0.04, 0.15, 6)
    obj = p.finish(coll)
    empty("lamp", (0.0, 0.0, LAMP_Z), coll, parent=obj, size=0.2)
