"""Aerial ropeway bucket, about 1870s: a sheet-iron tipping bucket on trunnions in a
hanger, the hanger offset to one side so it passes the tower saddles, and a
two-wheeled carriage that runs on the rope.

Travels towards +Y. Origin at the bottom of the bucket, on the vertical through the
rope. `rope` marks the rope's centre under the carriage wheels, 2.1 m above the
origin: put it on the tower's `rope_left` or `rope_right` line. The hanger bends out
towards +X, so on a two-rope line use it as modelled on the right-hand (+X) rope and
turned 180 degrees (travelling back) on the left-hand rope; it then clears the cross
arm on both.
"""

from logistically_blender import Part, empty

KEY = "ropeway_bucket"
CLASS = "Prop"

ROPE_Z = 2.1
OFFSET = 0.42


def build(coll, M):
    b = Part("bucket")
    iron, sheet = M["iron"], M["sheet_iron"]
    # Bucket: a flared tub, open at the top, hung on trunnions.
    b.lathe(sheet, "Z", (0, 0, 0), [(0.0, 0.0), (0.38, 0.0), (0.47, 0.75), (0.44, 0.75), (0.35, 0.05), (0.0, 0.05)], 12)
    b.lathe(iron, "Z", (0, 0, 0), [(0.46, 0.68), (0.5, 0.68), (0.5, 0.78), (0.46, 0.78)], 12, wrap=True)
    for s in (1, -1):
        b.cylinder(iron, "X", (s * 0.5, 0.0, 0.55), 0.05, 0.1, 6)
    # Bail over the bucket and the C-shaped hanger round to the carriage.
    for s in (1, -1):
        b.beam(iron, (s * 0.55, 0.0, 0.55), (s * 0.55, 0.0, 1.1), 0.05)
    b.beam(iron, (-0.55, 0.0, 1.1), (0.55, 0.0, 1.1), 0.05)
    b.beam(iron, (0.0, 0.0, 1.1), (OFFSET, 0.0, 1.35), 0.05)
    b.beam(iron, (OFFSET, 0.0, 1.35), (OFFSET, 0.0, ROPE_Z + 0.35), 0.06)
    b.beam(iron, (OFFSET, 0.0, ROPE_Z + 0.35), (0.0, 0.0, ROPE_Z + 0.35), 0.06)
    # Carriage frame and its two grooved wheels on the rope, and the grip.
    b.block(iron, -0.06, 0.06, -0.45, 0.45, ROPE_Z + 0.3, ROPE_Z + 0.4)
    for y in (-0.3, 0.3):
        b.lathe(iron, "X", (0.0, y, ROPE_Z + 0.12),
                [(0.04, -0.04), (0.12, -0.04), (0.1, 0.0), (0.12, 0.04), (0.04, 0.04)], 10, wrap=True)
        b.block(iron, -0.05, 0.05, y - 0.03, y + 0.03, ROPE_Z + 0.12, ROPE_Z + 0.3)
    b.block(iron, -0.07, 0.07, -0.08, 0.08, ROPE_Z - 0.12, ROPE_Z + 0.3)
    obj = b.finish(coll)
    empty("rope", (0.0, 0.0, ROPE_Z), coll, parent=obj, size=0.3)
