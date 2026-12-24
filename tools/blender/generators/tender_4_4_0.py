"""Eight-wheel tender for the 4-4-0: U-shaped water tank around a load of cordwood.

Front (the end that couples to the locomotive) faces +Y. 7.0 m over couplers.
"""

from logistically_blender import Part, empty
from logistically_kit import brake_wheel, car_underframe, coupler, coupler_empties, truck

KEY = "tender_4_4_0"
CLASS = "Tender"

COUPLER_Y = 3.5
DECK_Z = 1.15
TRUCK_Y = 2.0


def build(coll, M):
    b = Part("body")
    red, iron = M["loco_red"], M["iron"]
    car_underframe(b, M, 6.4, DECK_Z, iron, width=2.4, queenpost_y=0.8)

    # Water tank: full width at the back, two legs either side of the wood space.
    top = 2.45
    b.block(red, -1.35, 1.35, -3.2, -0.4, DECK_Z, top)
    for s in (1, -1):
        b.block(red, *sorted((s * 0.8, s * 1.35)), -0.4, 2.9, DECK_Z, top)
        # Lining stripe and top beading.
        b.block(M["coach_trim"], *sorted((s * 1.35, s * 1.36)), -3.15, 2.85, 2.26, 2.3)
        b.block(iron, *sorted((s * 1.33, s * 1.39)), -3.23, 2.93, top - 0.04, top + 0.02)
        # Wood racks: posts and boards above the tank legs.
        for y in (-0.3, 0.9, 2.1, 2.85):
            b.block(M["car_wood"], *sorted((s * 1.28, s * 1.34)), y - 0.05, y + 0.05, top, 2.95)
        b.block(M["car_wood"], *sorted((s * 1.3, s * 1.36)), -0.35, 2.9, 2.6, 2.75)
        b.block(M["car_wood"], *sorted((s * 1.3, s * 1.36)), -0.35, 2.9, 2.83, 2.95)
    b.block(iron, -1.38, 1.38, -3.23, -3.17, top - 0.04, top + 0.02)
    b.block(red, -0.8, 0.8, 2.75, 2.9, DECK_Z, 1.6)

    # Cordwood load, log ends showing to the fireman.
    b.block(M["wood"], -0.78, 0.78, -0.38, 2.7, DECK_Z, 2.3)
    for row, z in enumerate((1.4, 1.7, 2.0)):
        xs = [-0.66 + 0.22 * k for k in range(7)] if row % 2 == 0 else [-0.55 + 0.22 * k for k in range(6)]
        for x in xs:
            b.cylinder(M["log_end"], "Y", (x, 2.71, z), 0.1, 0.03, 8)
    for x in (-0.55, -0.33, -0.11, 0.11, 0.33, 0.55):
        b.cylinder(M["wood"], "Y", (x, 1.15, 2.4), 0.11, 3.0, 8)
    for x in (-0.44, -0.22, 0.0, 0.22, 0.44):
        b.cylinder(M["wood"], "Y", (x, 1.15, 2.58), 0.11, 2.6, 8)

    # Water hatch, tool box, rear lamp, steps.
    b.lathe(iron, "Z", (0, -2.0, 0), [(0.32, top - 0.05), (0.32, top + 0.12), (0.36, top + 0.14),
                                     (0.36, top + 0.18), (0.0, top + 0.2)], 14)
    b.block(M["car_wood"], -0.9, 0.9, -3.1, -2.75, top, top + 0.3)
    b.block(iron, -0.15, 0.15, -3.32, -3.1, top + 0.05, top + 0.4)
    b.cylinder(M["lamp_lens"], "Y", (0, -3.33, top + 0.22), 0.1, 0.02, 12)
    for s in (1, -1):
        for ey in (3.0, -3.0):
            b.block(iron, *sorted((s * 1.2, s * 1.4)), ey - 0.15, ey + 0.15, 0.55, 0.6)
    brake_wheel(b, M, 2.95, 2.35, x=1.05)

    coupler(b, M, COUPLER_Y, reach=0.45)
    coupler(b, M, -COUPLER_Y, reach=0.45)
    body = b.finish(coll)

    coupler_empties(coll, body, COUPLER_Y, -COUPLER_Y)
    empty("lamp_rear", (0, -3.34, top + 0.22), coll, parent=body, size=0.3, display="SINGLE_ARROW")
    truck("front", TRUCK_Y, 0.42, 1.5, 1, coll, body, M)
    truck("rear", -TRUCK_Y, 0.42, 1.5, 3, coll, body, M)
