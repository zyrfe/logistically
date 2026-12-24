"""Early oil tank car, about 1870: a riveted horizontal iron tank with a tall dome,
strapped down on timber saddles on a wooden flatcar frame, with running boards.

Front (the A end, without the brake wheel) faces +Y. 9.6 m over couplers.
"""

from logistically_blender import Part
from logistically_kit import brake_wheel, car_underframe, coupler, coupler_empties, truck

KEY = "tank_car"
CLASS = "FreightCar"

BODY_HALF = 4.4
COUPLER_Y = 4.8
DECK_Z = 1.12
TRUCK_Y = 3.2
TANK_R = 0.95
TANK_HALF = 3.95
TANK_Z = DECK_Z + 0.22 + TANK_R


def build(coll, M):
    b = Part("body")
    red, iron, wood, tank = M["freight_red"], M["iron"], M["car_wood"], M["tank_black"]
    h = BODY_HALF
    car_underframe(b, M, 2 * h, DECK_Z, red)
    # Running boards along both sides, with stake pockets.
    for s in (1, -1):
        b.block(wood, *sorted((s * 0.95, s * 1.38)), -h, h, DECK_Z, DECK_Z + 0.05)
        for k in range(6):
            y = -h + 0.5 + k * (2 * h - 1.0) / 5
            b.block(iron, *sorted((s * 1.3, s * 1.42)), y - 0.07, y + 0.07, DECK_Z - 0.12, DECK_Z + 0.02)

    # Timber saddles and the tank, with dished heads and riveted seams.
    for y in (-3.0, -1.0, 1.0, 3.0):
        b.block(wood, -0.95, 0.95, y - 0.15, y + 0.15, DECK_Z, DECK_Z + 0.5)
    e = TANK_HALF
    b.lathe(tank, "Y", (0, 0, TANK_Z),
            [(0.0, -e - 0.18), (0.55, -e - 0.12), (0.85, -e - 0.04), (TANK_R, -e + 0.08),
             (TANK_R, e - 0.08), (0.85, e + 0.04), (0.55, e + 0.12), (0.0, e + 0.18)], 18, phase=0.17)
    for y in (-2.6, -1.3, 1.3, 2.6):
        b.lathe(tank, "Y", (0, y, TANK_Z), [(TANK_R - 0.01, -0.03), (TANK_R + 0.02, -0.03),
                                         (TANK_R + 0.02, 0.03), (TANK_R - 0.01, 0.03)], 18, wrap=True, phase=0.17)
    # Iron straps holding the tank down to the frame.
    for y in (-2.0, 2.0):
        b.lathe(iron, "Y", (0, y, TANK_Z), [(TANK_R + 0.005, -0.04), (TANK_R + 0.03, -0.04),
                                         (TANK_R + 0.03, 0.04), (TANK_R + 0.005, 0.04)], 18, wrap=True, phase=0.17)
        for s in (1, -1):
            b.block(iron, *sorted((s * 0.9, s * 0.98)), y - 0.04, y + 0.04, DECK_Z - 0.1, TANK_Z)

    # Dome with its cover and safety valve, and a ladder up to it.
    top = TANK_Z + TANK_R
    b.cylinder(tank, "Z", (0, 0, top + 0.18), 0.5, 0.6, 16)
    b.lathe(tank, "Z", (0, 0, 0), [(0.0, top + 0.48), (0.56, top + 0.48), (0.56, top + 0.56),
                                   (0.3, top + 0.66), (0.0, top + 0.68)], 16)
    b.cylinder(M["brass"], "Z", (0.22, 0.0, top + 0.76), 0.05, 0.2, 6)
    for x in (0.95, 1.3):
        b.beam(iron, (x, 0.75, DECK_Z), (x * 0.4, 0.75, top + 0.3), 0.035)
    for k in range(1, 5):
        t = k / 5
        z = DECK_Z + t * (top + 0.3 - DECK_Z)
        b.beam(iron, (0.95 + t * (0.38 - 0.95), 0.75, z), (1.3 + t * (0.52 - 1.3), 0.75, z), 0.025)
    # Handrail along each side of the tank.
    for s in (1, -1):
        b.beam(iron, (s * (TANK_R + 0.12), -3.6, TANK_Z + 0.2), (s * (TANK_R + 0.12), 3.6, TANK_Z + 0.2), 0.03)
        for y in (-3.6, 0.0, 3.6):
            b.beam(iron, (s * TANK_R * 0.98, y, TANK_Z + 0.2), (s * (TANK_R + 0.12), y, TANK_Z + 0.2), 0.03)

    brake_wheel(b, M, -(h + 0.1), DECK_Z + 1.0)
    coupler(b, M, COUPLER_Y)
    coupler(b, M, -COUPLER_Y)
    body = b.finish(coll)
    coupler_empties(coll, body, COUPLER_Y, -COUPLER_Y)
    truck("front", TRUCK_Y, 0.42, 1.5, 1, coll, body, M)
    truck("rear", -TRUCK_Y, 0.42, 1.5, 3, coll, body, M)
