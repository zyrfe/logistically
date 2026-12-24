"""4-4-0 "American" type wood-burning locomotive, about 1870. Tender is separate.

Front faces +Y. Length over couplers 10.2 m, 60 in drivers, 30 in truck wheels,
balloon stack, wagon-top boiler, box headlamp.
"""

from logistically_blender import Part, arc, empty
from logistically_kit import coupler, coupler_empties, driver_wheelset, truck

KEY = "loco_4_4_0"
CLASS = "Locomotive"

COUPLER_Y = 5.1
BOILER_Z = 2.05
TRUCK_Y = 2.7
DRIVER_R = 0.76
DRIVER_YS = (-0.7, -3.0)


def build(coll, M):
    b = Part("body")
    iron, red = M["iron"], M["loco_red"]

    # Frames, pilot beam and pilot (cowcatcher).
    for s in (1, -1):
        b.block(iron, *sorted((s * 0.42, s * 0.56)), -4.7, 3.95, 0.7, 1.0)
    b.block(red, -1.3, 1.3, 3.95, 4.15, 0.72, 1.05)
    bottom = [(-1.2, 4.15, 0.1), (1.2, 4.15, 0.1), (0.0, 5.0, 0.1)]
    top = [(-1.2, 4.15, 0.95), (1.2, 4.15, 0.95), (0.0, 4.35, 0.95)]
    b.loft(red, [bottom, top])
    for k in range(-3, 4):
        x = 0.32 * k
        b.beam(iron, (x, 4.17 + 0.0 * x, 0.93), (x * 0.25, 4.9 - abs(x) * 0.6, 0.12), 0.04)

    # Cylinders, valve chests and the saddle under the smokebox.
    for s in (1, -1):
        b.cylinder(iron, "Y", (s * 1.0, TRUCK_Y, 1.05), 0.26, 0.9, 12)
        b.block(iron, *sorted((s * 0.86, s * 1.16)), TRUCK_Y - 0.36, TRUCK_Y + 0.36, 1.3, 1.5)
        # Crosshead guide, crosshead, main rod and side rod.
        b.beam(M["steel"], (s * 1.0, 2.25, 1.12), (s * 1.0, 1.35, 1.12), 0.05)
        b.beam(M["steel"], (s * 1.0, 2.25, 0.98), (s * 1.0, 1.35, 0.98), 0.05)
        b.block(M["steel"], *sorted((s * 0.94, s * 1.06)), 1.45, 1.65, 0.96, 1.14)
    # Crank pins: right side at the front of the wheel, left side at the top.
    r_pins = [(1.0, y + 0.3, DRIVER_R) for y in DRIVER_YS]
    l_pins = [(-1.0, y, DRIVER_R + 0.3) for y in DRIVER_YS]
    for pins, s in ((r_pins, 1), (l_pins, -1)):
        b.beam(M["steel"], pins[0], pins[1], 0.06, 0.12)
        b.beam(M["steel"], (s * 1.05, 1.55, 1.05), (s * 1.05, pins[0][1], pins[0][2]), 0.06, 0.1)
    b.block(iron, -0.75, 0.75, TRUCK_Y - 0.4, TRUCK_Y + 0.4, 0.9, 1.6)

    # Boiler: smokebox, wagon-top barrel and firebox.
    b.cylinder(iron, "Y", (0, 3.45, BOILER_Z), 0.66, 1.0, 20)
    b.lathe(iron, "Y", (0, 0, BOILER_Z), [(0.6, 3.95), (0.45, 4.0), (0.0, 4.02)], 20)
    b.lathe(M["russia_iron"], "Y", (0, 0, BOILER_Z),
            [(0.6, 2.95), (0.6, 0.3), (0.68, -0.5), (0.68, -2.3)], 20)
    for y, r in ((2.85, 0.6), (1.9, 0.6), (0.95, 0.6), (-0.5, 0.68), (-1.4, 0.68)):
        b.lathe(M["brass"], "Y", (0, 0, BOILER_Z),
                [(r - 0.01, y - 0.035), (r + 0.015, y - 0.035), (r + 0.015, y + 0.035), (r - 0.01, y + 0.035)],
                20, wrap=True)
    b.block(M["russia_iron"], -0.55, 0.55, -3.3, -1.7, 0.95, 1.7)

    # Balloon stack.
    b.lathe(iron, "Z", (0, 3.45, 0),
            [(0.22, 2.55), (0.22, 3.3), (0.32, 3.5), (0.66, 4.12), (0.69, 4.33), (0.58, 4.47), (0.0, 4.5)], 18)

    # Box headlamp on its bracket, lens facing forward.
    b.block(iron, -0.18, 0.18, 3.6, 4.0, 2.62, 2.78)
    b.block(red, -0.32, 0.32, 3.5, 4.08, 2.78, 3.36)
    b.prism(iron, "Y", [(-0.36, 3.36), (0.36, 3.36), (0.0, 3.52)], 3.46, 4.12)
    b.cylinder(iron, "Z", (0, 3.75, 3.6), 0.06, 0.25, 8)
    b.cylinder(M["lamp_lens"], "Y", (0, 4.09, 3.07), 0.2, 0.04, 16)
    b.lathe(M["brass"], "Y", (0, 0, 3.07),
            [(0.2, 4.07), (0.24, 4.07), (0.24, 4.12), (0.2, 4.12)], 16, wrap=True)

    # Sand dome, bell, steam dome with whistle.
    b.lathe(M["brass"], "Z", (0, 1.6, 0),
            [(0.36, 2.5), (0.36, 2.93), (0.31, 3.04), (0.17, 3.11), (0.0, 3.13)], 16)
    for s in (1, -1):
        b.beam(iron, (s * 0.2, 0.75, 2.6), (s * 0.2, 0.75, 3.12), 0.05)
    b.beam(iron, (-0.22, 0.75, 3.12), (0.22, 0.75, 3.12), 0.05)
    b.lathe(M["brass"], "Z", (0, 0.75, 0),
            [(0.0, 3.1), (0.07, 3.08), (0.11, 2.98), (0.13, 2.86), (0.18, 2.78), (0.0, 2.78)], 14)
    b.lathe(M["brass"], "Z", (0, -0.6, 0),
            [(0.4, 2.6), (0.4, 3.14), (0.33, 3.29), (0.18, 3.37), (0.0, 3.39)], 16)
    b.lathe(M["brass"], "Z", (0, -0.6, 0),
            [(0.05, 3.3), (0.05, 3.62), (0.08, 3.64), (0.0, 3.7)], 8)

    # Running boards along both sides.
    for s in (1, -1):
        b.block(iron, *sorted((s * 0.95, s * 1.3)), -2.25, 2.2, 1.5, 1.55)

    # Cab: floor above the rear drivers, windows, open back, arched roof.
    b.block(red, -1.35, 1.35, -4.6, -2.25, 1.6, 3.55)
    for s in (1, -1):
        for y0, y1 in ((-3.25, -2.55), (-4.3, -3.55)):
            b.block(M["glass"], *sorted((s * 1.35, s * 1.37)), y0, y1, 2.45, 3.2)
        b.block(M["glass"], *sorted((s * 0.75, s * 1.15)), -2.25, -2.23, 2.6, 3.25)
        b.block(iron, *sorted((s * 1.36, s * 1.39)), -4.6, -2.25, 1.6, 1.68)
    b.block(M["glass"], -0.95, 0.95, -4.62, -4.6, 1.75, 3.25)
    roof = arc(0.0, 3.5, 1.5, 0.35, 180, 0, 10) + [(1.5, 3.44), (-1.5, 3.44)]
    b.prism(M["freight_roof"], "Y", roof, -4.75, -2.1)

    # Footplate and drawbar at the back; drawhead over the pilot at the front.
    b.block(iron, -1.35, 1.35, -4.85, -4.6, 1.3, 1.6)
    coupler(b, M, COUPLER_Y, reach=0.95)
    coupler(b, M, -COUPLER_Y, reach=0.3)
    body = b.finish(coll)

    coupler_empties(coll, body, COUPLER_Y, -COUPLER_Y)
    empty("stack", (0, 3.45, 4.5), coll, parent=body, size=0.4)
    empty("lamp_front", (0, 4.13, 3.07), coll, parent=body, size=0.3, display="SINGLE_ARROW")

    # Leading truck (a real bogie) and the two rigid driving axles.
    truck("front", TRUCK_Y, 0.38, 1.6, 1, coll, body, M, segments=14)
    driver_wheelset("wheelset_3", DRIVER_R, DRIVER_YS[0], coll, body, M, crank_angle=0.0)
    driver_wheelset("wheelset_4", DRIVER_R, DRIVER_YS[1], coll, body, M, crank_angle=0.0)
    # The rigid driving wheelbase turns about its middle: a virtual rear pivot.
    empty("pivot_rear", (0, sum(DRIVER_YS) / 2, 0), coll, parent=body, size=0.6, display="ARROWS")
