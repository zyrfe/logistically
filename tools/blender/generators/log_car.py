"""Skeleton log car, about 1870: two heavy centre sills on queenpost truss rods, log
bunks over the trucks and at the quarter points with tall stakes, no deck. Shown empty.

Front (the A end, without the brake wheel) faces +Y. 10.0 m over couplers.
"""

from logistically_blender import Part
from logistically_kit import brake_wheel, coupler, coupler_empties, truck

KEY = "log_car"
CLASS = "FreightCar"

SILL_HALF = 4.6
COUPLER_Y = 5.0
DECK_Z = 1.12
TRUCK_Y = 3.4
BUNK_Z = DECK_Z + 0.3
STAKE_TOP = 2.75


def build(coll, M):
    b = Part("body")
    red, iron, wood, timber = M["freight_red"], M["iron"], M["car_wood"], M["timber"]
    h = SILL_HALF
    # Two centre sills and the end sills.
    for x in (-0.42, 0.42):
        b.block(red, x - 0.15, x + 0.15, -h, h, DECK_Z - 0.34, DECK_Z)
    for s in (1, -1):
        b.block(red, -1.0, 1.0, *sorted((s * h, s * (h - 0.25))), DECK_Z - 0.4, DECK_Z + 0.05)
    # Queenpost truss rods under the sills.
    for x in (-0.42, 0.42):
        pts = [(x, -(h - 0.4), DECK_Z - 0.3), (x, -1.4, 0.5), (x, 1.4, 0.5), (x, h - 0.4, DECK_Z - 0.3)]
        for a, c in zip(pts, pts[1:]):
            b.beam(iron, a, c, 0.04)
    for y in (-1.4, 1.4):
        b.block(iron, -0.6, 0.6, y - 0.05, y + 0.05, 0.48, DECK_Z - 0.32)

    # Log bunks with stakes: heavy ones over the trucks, lighter at the middle.
    for y, heavy in ((-TRUCK_Y, True), (TRUCK_Y, True), (-1.15, False), (1.15, False)):
        d = 0.2 if heavy else 0.14
        b.block(timber, -1.35, 1.35, y - d, y + d, DECK_Z, BUNK_Z)
        if heavy:
            b.block(red, -1.1, 1.1, y - 0.17, y + 0.17, DECK_Z - 0.42, DECK_Z - 0.34)
        for s in (1, -1):
            x0, x1 = sorted((s * 1.2, s * 1.34))
            b.block(wood, x0, x1, y - 0.07, y + 0.07, BUNK_Z, STAKE_TOP)
            b.block(iron, *sorted((s * 1.17, s * 1.38)), y - 0.11, y + 0.11, BUNK_Z, BUNK_Z + 0.16)
        # A chain lying slack across each bunk.
        b.beam(iron, (-1.15, y + d + 0.02, BUNK_Z + 0.02), (1.15, y + d + 0.02, BUNK_Z + 0.02), 0.03)

    # Brake staff on the end sill at the B end, and steps.
    brake_wheel(b, M, -(h + 0.08), DECK_Z + 1.0, x=0.0)
    for s in (1, -1):
        for ey in (h - 0.15, -(h - 0.15)):
            b.block(iron, *sorted((s * 0.95, s * 1.2)), ey - 0.15, ey + 0.15, 0.55, 0.6)

    coupler(b, M, COUPLER_Y)
    coupler(b, M, -COUPLER_Y)
    body = b.finish(coll)
    coupler_empties(coll, body, COUPLER_Y, -COUPLER_Y)
    truck("front", TRUCK_Y, 0.42, 1.5, 1, coll, body, M)
    truck("rear", -TRUCK_Y, 0.42, 1.5, 3, coll, body, M)
