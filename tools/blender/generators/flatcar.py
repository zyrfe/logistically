"""Wooden flatcar, about 1870: plank deck, stake pockets, queenpost truss rods.

Front (the A end) faces +Y. 10.0 m over couplers.
"""

from logistically_blender import Part
from logistically_kit import brake_wheel, car_underframe, coupler, coupler_empties, truck

KEY = "flatcar"
CLASS = "FreightCar"

BODY_HALF = 4.6
COUPLER_Y = 5.0
DECK_Z = 1.12
TRUCK_Y = 3.4


def build(coll, M):
    b = Part("body")
    iron, wood = M["iron"], M["car_wood"]
    h = BODY_HALF
    car_underframe(b, M, 2 * h, DECK_Z, M["freight_red"], queenpost_y=1.4)
    # Deck planks laid across the car, with small gaps showing.
    n = 23
    step = 2 * h / n
    for k in range(n):
        y = -h + step * (k + 0.5)
        b.block(wood, -1.32, 1.32, y - step / 2 + 0.01, y + step / 2 - 0.01, DECK_Z, DECK_Z + 0.07)
    for s in (1, -1):
        for k in range(8):
            y = -h + 0.4 + k * (2 * h - 0.8) / 7
            b.block(iron, *sorted((s * 1.32, s * 1.42)), y - 0.07, y + 0.07, DECK_Z - 0.12, DECK_Z + 0.02)
    brake_wheel(b, M, -(h + 0.1), DECK_Z + 1.0, x=0.0)

    coupler(b, M, COUPLER_Y)
    coupler(b, M, -COUPLER_Y)
    body = b.finish(coll)
    coupler_empties(coll, body, COUPLER_Y, -COUPLER_Y)
    truck("front", TRUCK_Y, 0.42, 1.5, 1, coll, body, M)
    truck("rear", -TRUCK_Y, 0.42, 1.5, 3, coll, body, M)
