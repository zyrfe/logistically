"""Wooden stock car, about 1870: the boxcar's frame and roof with open slatted sides
and door for livestock, outside braces, roof walk, brake wheel at the B end.

Front (the A end, without the brake wheel) faces +Y. 9.6 m over couplers.
"""

from logistically_blender import Part
from logistically_kit import brake_wheel, car_underframe, coupler, coupler_empties, truck

KEY = "stock_car"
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
    # Floor, solid ends, and a dark ceiling under the roof seen through the slats.
    b.block(wood, -1.26, 1.26, -h, h, DECK_Z, DECK_Z + 0.06)
    for s in (1, -1):
        b.block(red, -1.3, 1.3, *sorted((s * h, s * (h - 0.08))), DECK_Z, EAVE_Z)
    b.block(M["doorway"], -1.26, 1.26, -h + 0.08, h - 0.08, EAVE_Z - 0.08, EAVE_Z - 0.04)

    posts = [-h + 0.05, -3.3, -2.2, -1.0, 1.0, 2.2, 3.3, h - 0.05]
    slats = 8
    for s in (1, -1):
        x0, x1 = sorted((s * 1.24, s * 1.3))
        # Horizontal slats with gaps between them.
        span = EAVE_Z - 0.12 - (DECK_Z + 0.1)
        pitch = span / slats
        for k in range(slats):
            z = DECK_Z + 0.1 + k * pitch
            b.block(red, x0, x1, -h + 0.08, h - 0.08, z + 0.02, z + pitch * 0.55)
        # Framing outside the slats: posts, sill and plate, diagonal braces.
        p0, p1 = sorted((s * 1.3, s * 1.35))
        for y in posts:
            b.block(wood, p0, p1, y - 0.05, y + 0.05, DECK_Z, EAVE_Z)
        b.block(wood, p0, p1, -h, h, EAVE_Z - 0.12, EAVE_Z)
        b.block(wood, p0, p1, -h, h, DECK_Z, DECK_Z + 0.12)
        for ya, yb in zip(posts, posts[1:]):
            if ya < 0 < yb:
                continue
            lo, hi = (ya, yb) if ya < 0 else (yb, ya)
            b.beam(wood, (s * 1.33, lo, DECK_Z + 0.12), (s * 1.33, hi, EAVE_Z - 0.12), 0.07, 0.04, up=(s, 0, 0))
        # Slatted sliding door on its track.
        d0, d1 = sorted((s * 1.36, s * 1.4))
        for k in range(slats):
            z = DECK_Z + 0.1 + k * pitch
            b.block(red, d0, d1, -0.9, 0.9, z + 0.02, z + pitch * 0.55)
        for y in (-0.9, 0.0, 0.9):
            b.block(wood, *sorted((s * 1.4, s * 1.43)), y - 0.05, y + 0.05, DECK_Z + 0.1, EAVE_Z - 0.15)
        b.block(iron, *sorted((s * 1.35, s * 1.44)), -1.9, 1.9, EAVE_Z - 0.17, EAVE_Z - 0.12)
        for k in range(6):
            z = 1.45 + 0.32 * k
            b.beam(iron, (s * 1.42, h - 0.55, z), (s * 1.42, h - 0.15, z), 0.025)

    roof = [(-1.45, EAVE_Z - 0.04), (1.45, EAVE_Z - 0.04), (1.45, EAVE_Z + 0.02),
            (0.0, EAVE_Z + 0.24), (-1.45, EAVE_Z + 0.02)]
    b.prism(M["freight_roof"], "Y", roof, -h - 0.12, h + 0.12)
    b.block(wood, -0.25, 0.25, -h - 0.1, h + 0.1, EAVE_Z + 0.22, EAVE_Z + 0.27)
    brake_wheel(b, M, -(h + 0.12), EAVE_Z + 0.55)

    coupler(b, M, COUPLER_Y)
    coupler(b, M, -COUPLER_Y)
    body = b.finish(coll)
    coupler_empties(coll, body, COUPLER_Y, -COUPLER_Y)
    truck("front", TRUCK_Y, 0.42, 1.5, 1, coll, body, M)
    truck("rear", -TRUCK_Y, 0.42, 1.5, 3, coll, body, M)
