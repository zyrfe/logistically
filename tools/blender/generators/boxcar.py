"""Wooden boxcar, about 1870: 28 ft body, outside braced, roof walk, brake wheel above
the roof at the B end, queenpost truss rods, archbar trucks.

Front (the A end, without the brake wheel) faces +Y. 9.6 m over couplers.
"""

from logistically_blender import Part
from logistically_kit import brake_wheel, car_underframe, coupler, coupler_empties, truck

KEY = "boxcar"
CLASS = "FreightCar"

BODY_HALF = 4.4
COUPLER_Y = 4.8
DECK_Z = 1.12
EAVE_Z = 3.3
TRUCK_Y = 3.2


def build(coll, M):
    b = Part("body")
    red, iron, wood = M["freight_red"], M["iron"], M["car_wood"]
    h = BODY_HALF
    car_underframe(b, M, 2 * h, DECK_Z, red)
    b.block(red, -1.3, 1.3, -h, h, DECK_Z, EAVE_Z)

    # Outside framing: posts and diagonal braces in each panel; door in the middle.
    posts = [-h + 0.05, -3.3, -2.2, -1.0, 1.0, 2.2, 3.3, h - 0.05]
    for s in (1, -1):
        x0, x1 = sorted((s * 1.3, s * 1.34))
        for y in posts:
            b.block(wood, x0, x1, y - 0.05, y + 0.05, DECK_Z, EAVE_Z)
        b.block(wood, x0, x1, -h, h, EAVE_Z - 0.12, EAVE_Z)
        b.block(wood, x0, x1, -h, h, DECK_Z, DECK_Z + 0.1)
        for ya, yb in zip(posts, posts[1:]):
            if ya < 0 < yb:
                continue
            lo, hi = (ya, yb) if ya < 0 else (yb, ya)
            b.beam(wood, (s * 1.32, lo, DECK_Z + 0.1), (s * 1.32, hi, EAVE_Z - 0.12), 0.07, 0.04, up=(s, 0, 0))
        # Sliding door, its track, and a ladder at the A end.
        b.block(red, *sorted((s * 1.33, s * 1.38)), -0.9, 0.9, DECK_Z + 0.1, EAVE_Z - 0.15)
        for y in (-0.9, -0.3, 0.3, 0.9):
            b.block(wood, *sorted((s * 1.38, s * 1.4)), y - 0.04, y + 0.04, DECK_Z + 0.1, EAVE_Z - 0.15)
        b.block(iron, *sorted((s * 1.34, s * 1.42)), -1.9, 1.9, EAVE_Z - 0.17, EAVE_Z - 0.12)
        for k in range(6):
            z = 1.45 + 0.32 * k
            b.beam(iron, (s * 1.4, h - 0.55, z), (s * 1.4, h - 0.15, z), 0.025)

    # Gable roof with overhangs, and the roof walk.
    roof = [(-1.45, EAVE_Z - 0.04), (1.45, EAVE_Z - 0.04), (1.45, EAVE_Z + 0.02),
            (0.0, EAVE_Z + 0.24), (-1.45, EAVE_Z + 0.02)]
    b.prism(M["freight_roof"], "Y", roof, -h - 0.12, h + 0.12)
    b.block(wood, -0.25, 0.25, -h - 0.1, h + 0.1, EAVE_Z + 0.22, EAVE_Z + 0.27)
    for y in (h, -h):
        b.block(wood, -1.2, 1.2, *sorted((y, y * 0.93)), EAVE_Z + 0.2, EAVE_Z + 0.25)

    # Hand brake at the B end, standing above the roof.
    brake_wheel(b, M, -(h + 0.12), EAVE_Z + 0.55)

    coupler(b, M, COUPLER_Y)
    coupler(b, M, -COUPLER_Y)
    body = b.finish(coll)
    coupler_empties(coll, body, COUPLER_Y, -COUPLER_Y)
    truck("front", TRUCK_Y, 0.42, 1.5, 1, coll, body, M)
    truck("rear", -TRUCK_Y, 0.42, 1.5, 3, coll, body, M)
