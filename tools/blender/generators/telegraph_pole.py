"""Telegraph pole beside the line: a tapered round pole with one crossarm carrying four
glass insulators on wooden pins, braced to the pole, and a short step at the foot.

The crossarm runs across the track (along X) so the wires run along Y, parallel to
the line; plant poles every 40 to 60 m about 4 m from the track centreline. Origin at
ground level on the pole's axis. `wire_1` ... `wire_4` mark the top of each insulator,
numbered from -X to +X, where the wires rest (5.9 m up).
"""

from logistically_blender import Part, empty

KEY = "telegraph_pole"
CLASS = "Prop"

HEIGHT = 6.6
ARM_Z = 6.0
PINS = (-0.75, -0.3, 0.3, 0.75)


def build(coll, M):
    p = Part("pole")
    wood = M["weathered"]
    p.lathe(wood, "Z", (0.0, 0.0, 0.0), [(0.0, -0.3), (0.13, -0.3), (0.12, 0.0), (0.09, HEIGHT), (0.0, HEIGHT + 0.05)], 8)
    # Crossarm and the two braces under it.
    p.block(wood, -0.95, 0.95, 0.1, 0.22, ARM_Z - 0.1, ARM_Z)
    for s in (1, -1):
        p.beam(M["iron"], (0.0, 0.16, ARM_Z - 0.6), (s * 0.55, 0.16, ARM_Z - 0.1), 0.03)
    for x in PINS:
        p.cylinder(wood, "Z", (x, 0.16, ARM_Z + 0.04), 0.025, 0.08, 5)
        p.lathe(M["insulator"], "Z", (x, 0.16, ARM_Z),
                [(0.0, 0.07), (0.055, 0.07), (0.05, 0.13), (0.035, 0.17), (0.0, 0.18)], 6)
    obj = p.finish(coll)
    for i, x in enumerate(PINS, start=1):
        empty(f"wire_{i}", (x, 0.16, ARM_Z + 0.18), coll, parent=obj, size=0.15)
