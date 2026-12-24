"""Aerial ropeway tower, about 1870s: a braced four-post timber trestle with a cross
arm at the top carrying a saddle for each of the two ropes, one loaded and one
returning.

The ropes run along Blender Y (the front, +Y, is either way along the line). Origin
at ground level in the middle of the footprint. `rope_left` (at -X) and `rope_right`
(at +X) mark the rope's centre where it lies in each saddle, 8.4 m up and 2.6 m apart.
Use `ropeway_bucket`'s `rope` point to hang buckets on the same line.
"""

from logistically_blender import Part, empty

KEY = "ropeway_tower"
CLASS = "Structure"

HEIGHT = 7.6
BASE = 1.5
TOP = 0.55
ARM = 1.55
ROPE_X = 1.3
ROPE_Z = 8.4


def build(coll, M):
    b = Part("tower")
    timber, iron = M["timber"], M["iron"]

    def leg(sx, sy, z):
        r = BASE + (TOP - BASE) * z / HEIGHT
        return (sx * r, sy * r * 0.6, z)

    for sx in (1, -1):
        for sy in (1, -1):
            x, y, _ = leg(sx, sy, 0.0)
            b.block(M["stone"], x - 0.3, x + 0.3, y - 0.3, y + 0.3, 0.0, 0.3)
            b.beam(timber, leg(sx, sy, 0.2), leg(sx, sy, HEIGHT), 0.2)
    levels = (0.4, 3.0, 5.6, HEIGHT - 0.1)
    for z0, z1 in zip(levels, levels[1:]):
        for (ax, ay), (bx, by) in (((1, 1), (-1, 1)), ((1, -1), (-1, -1)), ((1, 1), (1, -1)), ((-1, 1), (-1, -1))):
            b.beam(timber, leg(ax, ay, z1), leg(bx, by, z1), 0.12)
            b.beam(timber, leg(ax, ay, z0), leg(bx, by, z1), 0.07, 0.14)
    # Cross arm with its knee braces, and the two saddles.
    b.block(timber, -ARM, ARM, -0.18, 0.18, HEIGHT, HEIGHT + 0.3)
    for s in (1, -1):
        b.beam(timber, leg(s, 1, HEIGHT - 1.4), (s * (ARM - 0.3), 0.0, HEIGHT), 0.1)
        b.beam(timber, leg(s, -1, HEIGHT - 1.4), (s * (ARM - 0.3), 0.0, HEIGHT), 0.1)
        x = s * ROPE_X
        b.block(iron, x - 0.12, x + 0.12, -0.6, 0.6, HEIGHT + 0.3, ROPE_Z - 0.2)
        b.prism(iron, "X", [(-0.8, ROPE_Z - 0.2), (0.8, ROPE_Z - 0.2), (0.6, ROPE_Z - 0.03), (0.0, ROPE_Z - 0.02),
                            (-0.6, ROPE_Z - 0.03)], x - 0.1, x + 0.1)
    # A ladder to the arm.
    for dx in (-0.2, 0.2):
        b.beam(timber, (dx, -BASE * 0.6 - 0.1, 0.0), (dx, -TOP * 0.6 - 0.1, HEIGHT), 0.05)
    for k in range(1, 22):
        t = k / 22
        y = -(BASE + (TOP - BASE) * t) * 0.6 - 0.1
        b.beam(timber, (-0.2, y, HEIGHT * t), (0.2, y, HEIGHT * t), 0.035)
    obj = b.finish(coll)
    empty("rope_left", (-ROPE_X, 0.0, ROPE_Z), coll, parent=obj, size=0.3)
    empty("rope_right", (ROPE_X, 0.0, ROPE_Z), coll, parent=obj, size=0.3)
