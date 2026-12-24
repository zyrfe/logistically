"""Low-sided wooden gondola (coal or ballast car), about 1870, with outside stakes.

Front (the A end) faces +Y. 9.6 m over couplers.
"""

from logistically_blender import Part
from logistically_kit import brake_wheel, car_underframe, coupler, coupler_empties, truck

KEY = "gondola"
CLASS = "FreightCar"

BODY_HALF = 4.4
COUPLER_Y = 4.8
DECK_Z = 1.12
TOP_Z = 1.95
TRUCK_Y = 3.2


def build(coll, M):
    b = Part("body")
    red, iron, wood = M["freight_red"], M["iron"], M["car_wood"]
    h = BODY_HALF
    car_underframe(b, M, 2 * h, DECK_Z, red)
    b.block(wood, -1.22, 1.22, -h + 0.08, h - 0.08, DECK_Z, DECK_Z + 0.06)
    for s in (1, -1):
        b.block(red, *sorted((s * 1.22, s * 1.3)), -h, h, DECK_Z, TOP_Z)
        b.block(red, -1.22, 1.22, *sorted((s * h, s * (h - 0.08))), DECK_Z, TOP_Z)
        b.block(wood, *sorted((s * 1.2, s * 1.33)), -h, h, TOP_Z - 0.04, TOP_Z + 0.03)
        for k in range(9):
            y = -h + 0.3 + k * (2 * h - 0.6) / 8
            b.block(wood, *sorted((s * 1.3, s * 1.37)), y - 0.05, y + 0.05, DECK_Z - 0.2, TOP_Z)
            b.block(iron, *sorted((s * 1.3, s * 1.39)), y - 0.07, y + 0.07, DECK_Z - 0.05, DECK_Z + 0.05)
    brake_wheel(b, M, -(h + 0.12), TOP_Z + 0.4)

    coupler(b, M, COUPLER_Y)
    coupler(b, M, -COUPLER_Y)
    body = b.finish(coll)
    coupler_empties(coll, body, COUPLER_Y, -COUPLER_Y)
    truck("front", TRUCK_Y, 0.42, 1.5, 1, coll, body, M)
    truck("rear", -TRUCK_Y, 0.42, 1.5, 3, coll, body, M)
