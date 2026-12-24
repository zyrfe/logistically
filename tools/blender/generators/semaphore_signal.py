"""Wooden semaphore signal mast, about 1870s: tapered post, ladder, lamp platform, one
arm with a spectacle of red and green glasses in front of the lamp.

The front, the face a driver sees, faces +Y: turn the signal to look at the trains it
governs. The arm extends to the driver's right (Blender -X). The `arm` object turns
about its origin (the arm pivot) about its local Y axis; positive angles lower the
blade. Origin at the foot of the mast at ground level.
"""

from logistically_blender import Part, empty

KEY = "semaphore_signal"
CLASS = "Prop"

TOP = 7.5
PIVOT = (0.0, 0.2, 6.6)


def build(coll, M):
    b = Part("mast")
    white, iron, timber = M["signal_white"], M["iron"], M["timber"]
    b.block(M["stone"], -0.4, 0.4, -0.4, 0.4, 0.0, 0.3)
    b.loft(white, [[(-0.15, -0.15, 0.3), (0.15, -0.15, 0.3), (0.15, 0.15, 0.3), (-0.15, 0.15, 0.3)],
                   [(-0.09, -0.09, TOP), (0.09, -0.09, TOP), (0.09, 0.09, TOP), (-0.09, 0.09, TOP)]])
    b.lathe(M["signal_red"], "Z", (0, 0, 0), [(0.0, TOP), (0.14, TOP + 0.05), (0.14, TOP + 0.15), (0.0, TOP + 0.35)], 8)

    # Ladder on the back, up to a small platform under the lamp.
    for x in (-0.2, 0.2):
        b.beam(iron, (x, -0.3, 0.3), (x, -0.3, 6.1), 0.035)
    for k in range(16):
        z = 0.6 + k * 0.34
        b.beam(iron, (-0.2, -0.3, z), (0.2, -0.3, z), 0.025)
    b.block(timber, -0.45, 0.45, -0.75, -0.05, 5.95, 6.0)
    for x in (-0.45, 0.45):
        b.beam(iron, (x, -0.75, 6.0), (x, -0.75, 6.9), 0.03)
    b.beam(iron, (-0.45, -0.75, 6.9), (0.45, -0.75, 6.9), 0.03)

    # Lamp on a bracket to the left of the mast (seen from the front), lens forward.
    b.block(iron, 0.09, 0.32, -0.05, 0.05, 6.1, 6.16)
    b.block(iron, 0.22, 0.5, -0.15, 0.15, 6.16, 6.5)
    b.cylinder(iron, "Z", (0.36, 0.0, 6.6), 0.05, 0.25, 8)
    b.cylinder(M["lamp_lens"], "Y", (0.36, 0.16, 6.33), 0.08, 0.03, 10)
    # Arm pivot boss.
    b.cylinder(iron, "Y", (PIVOT[0], 0.12, PIVOT[2]), 0.07, 0.12, 8)
    mast = b.finish(coll)

    # The arm, in its own object so the game can turn it.
    a = Part("arm")
    a.block(M["signal_red"], -1.65, -0.12, 0.0, 0.04, -0.12, 0.12)
    a.block(M["signal_white"], -1.45, -1.3, 0.04, 0.05, -0.12, 0.12)
    # Spectacle casting reaching across to the lamp, with its two glasses.
    a.block(iron, -0.12, 0.5, 0.0, 0.03, -0.06, 0.06)
    a.block(iron, 0.22, 0.5, 0.0, 0.03, -0.62, 0.06)
    a.cylinder(M["lens_red"], "Y", (0.36, 0.02, -0.27), 0.085, 0.04, 10)
    a.cylinder(M["lens_green"], "Y", (0.36, 0.02, -0.5), 0.085, 0.04, 10)
    a.finish(coll, location=PIVOT, parent=mast)

    empty("lamp", (0.36, 0.18, 6.33), coll, parent=mast, size=0.3, display="SINGLE_ARROW")
