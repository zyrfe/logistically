"""Belt conveyor on a timber trestle, 10 m long: two stringers carrying the troughed
upper belt on idlers and the return belt below, a plank walkway with a hand rail on
one side, and one trestle bent in the middle.

Tileable: the conveyor runs along Blender Y (its manifest length, exactly 10 m) with
flat ends and a constant cross-section; idlers and posts repeat at a pitch that
divides 10 m, so copies placed end to end every 10 m make one continuous conveyor.
The load travels towards +Y. Origin at ground level in the middle. `belt_front` and
`belt_rear` mark the top of the belt on the centreline at each end, 1.4 m up. The
walkway is on the +X side.
"""

from logistically_blender import Part, empty

KEY = "conveyor_segment"
CLASS = "Structure"

LENGTH = 10.0
BELT_Z = 1.4
HALF_BELT = 0.45
IDLER_PITCH = 1.25


def build(coll, M):
    b = Part("conveyor")
    h = LENGTH / 2
    timber, iron, belt = M["timber"], M["iron"], M["belt"]
    # Stringers either side, belt troughed between them, return belt underneath.
    for s in (1, -1):
        b.block(timber, *sorted((s * 0.62, s * 0.76)), -h, h, BELT_Z - 0.45, BELT_Z - 0.05)
    b.prism(belt, "Y", [(-HALF_BELT, BELT_Z + 0.08), (-0.2, BELT_Z - 0.02), (0.2, BELT_Z - 0.02),
                        (HALF_BELT, BELT_Z + 0.08), (HALF_BELT, BELT_Z + 0.06), (0.2, BELT_Z - 0.04),
                        (-0.2, BELT_Z - 0.04), (-HALF_BELT, BELT_Z + 0.06)], -h, h)
    b.block(belt, -HALF_BELT, HALF_BELT, -h, h, BELT_Z - 0.4, BELT_Z - 0.38)
    # Walkway and hand rail on the +X side.
    b.block(M["plank_light"], 0.76, 1.4, -h, h, BELT_Z - 0.5, BELT_Z - 0.44)
    b.block(timber, 1.33, 1.4, -h, h, BELT_Z + 0.45, BELT_Z + 0.5)
    b.block(timber, 1.33, 1.4, -h, h, BELT_Z + 0.0, BELT_Z + 0.04)
    y = -h + IDLER_PITCH / 2
    while y < h:
        # Troughing idlers above, return idler below.
        b.cylinder(iron, "X", (0.0, y, BELT_Z - 0.06), 0.05, 0.42, 6)
        for s in (1, -1):
            b.beam(iron, (s * 0.2, y, BELT_Z - 0.06), (s * 0.46, y, BELT_Z + 0.04), 0.09)
        b.cylinder(iron, "X", (0.0, y, BELT_Z - 0.44), 0.04, 1.0, 6)
        y += IDLER_PITCH
    y = -h + 1.25
    while y < h:
        b.block(timber, 1.33, 1.4, y - 0.04, y + 0.04, BELT_Z - 0.44, BELT_Z + 0.45)
        y += 2.5
    # The trestle bent in the middle, on footings.
    for x in (-0.7, 1.35):
        b.block(M["stone"], x - 0.2, x + 0.2, -0.2, 0.2, 0.0, 0.2)
        b.block(timber, x - 0.08, x + 0.08, -0.08, 0.08, 0.2, BELT_Z - 0.5)
    b.block(timber, -0.85, 1.45, -0.1, 0.1, BELT_Z - 0.65, BELT_Z - 0.5)
    b.beam(timber, (-0.7, 0.1, 0.3), (1.35, 0.1, BELT_Z - 0.7), 0.05, 0.14)
    obj = b.finish(coll)
    empty("belt_front", (0.0, h, BELT_Z + 0.08), coll, parent=obj, size=0.3, display="SINGLE_ARROW")
    empty("belt_rear", (0.0, -h, BELT_Z + 0.08), coll, parent=obj, size=0.3, display="SINGLE_ARROW")
