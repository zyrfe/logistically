"""Ground switch stand, about 1870: a cast-iron stand on two timber headblocks, a
throw lever, and a tall spindle carrying a target and a lamp that turn with the switch.

Faces the track (+Y). Origin at ground level at the foot of the spindle. The
`track_centre` empty marks the track's centreline (running along X), 2.2 m away. The
`target` object turns about its local Z axis at its origin (the spindle): as modelled
the red target faces along the track (switch set for the main line); turn it 90 degrees
to show it to approaching drivers (set for the siding). `lamp` is the lamp's centre.
"""

from logistically_blender import Part, empty

KEY = "switch_stand"
CLASS = "Prop"

TRACK = 2.2
TARGET_Z = 1.9


def build(coll, M):
    b = Part("stand")
    iron, timber = M["iron"], M["timber"]
    # Two headblock ties running out to the track, and the stand bolted to them.
    for x in (-0.3, 0.3):
        b.block(timber, x - 0.12, x + 0.12, -0.6, TRACK - 0.9, 0.0, 0.18)
    b.loft(iron, [[(-0.35, -0.25, 0.18), (0.35, -0.25, 0.18), (0.35, 0.25, 0.18), (-0.35, 0.25, 0.18)],
                  [(-0.2, -0.15, 0.6), (0.2, -0.15, 0.6), (0.2, 0.15, 0.6), (-0.2, 0.15, 0.6)]])
    b.block(iron, -0.22, 0.22, -0.17, 0.17, 0.6, 0.7)
    # Throw lever, lying down and latched, and the connecting rod towards the points.
    b.beam(iron, (0.0, 0.0, 0.72), (-0.9, -0.15, 0.4), 0.05)
    b.block(iron, -0.98, -0.82, -0.25, -0.05, 0.18, 0.42)
    b.beam(iron, (0.0, 0.1, 0.35), (0.0, TRACK - 1.0, 0.25), 0.04)
    stand = b.finish(coll)

    t = Part("target")
    t.cylinder(iron, "Z", (0.0, 0.0, (0.7 + TARGET_Z + 0.5) / 2), 0.035, TARGET_Z + 0.5 - 0.7, 6)
    # Round red target, edge-on to the track as modelled.
    t.cylinder(M["signal_red"], "X", (0.0, 0.0, TARGET_Z), 0.3, 0.03, 14)
    t.lathe(M["signal_white"], "X", (0.0, 0.0, TARGET_Z),
            [(0.3, -0.02), (0.34, -0.02), (0.34, 0.02), (0.3, 0.02)], 14, wrap=True)
    # Lamp on top, lenses facing the same way as the target.
    lz = TARGET_Z + 0.65
    t.block(iron, -0.12, 0.12, -0.12, 0.12, lz - 0.17, lz + 0.15)
    t.lathe(iron, "Z", (0.0, 0.0, 0.0), [(0.0, lz + 0.15), (0.16, lz + 0.15), (0.0, lz + 0.32)], 8)
    for s in (1, -1):
        t.cylinder(M["lens_red"], "X", (s * 0.125, 0.0, lz), 0.07, 0.02, 10)
        t.cylinder(M["lens_green"], "Y", (0.0, s * 0.125, lz), 0.07, 0.02, 10)
    t.finish(coll, location=(0.0, 0.0, 0.0), parent=stand)
    empty("lamp", (0.0, 0.0, TARGET_Z + 0.65), coll, parent=stand, size=0.3)
    empty("track_centre", (0.0, TRACK, 0.0), coll, parent=stand, size=1.0, display="SINGLE_ARROW")
