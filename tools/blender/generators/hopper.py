"""Small wooden twin-hopper coal and ore car, about 1870: high plank sides with outside
stakes, sloping end floors, two hopper pockets with drop doors between the trucks.
Shown empty.

Front (the A end, without the brake wheel) faces +Y. 8.8 m over couplers.
"""

from logistically_blender import Part
from logistically_build import thick
from logistically_kit import brake_wheel, coupler, coupler_empties, truck

KEY = "hopper"
CLASS = "FreightCar"

BODY_HALF = 4.0
COUPLER_Y = 4.4
DECK_Z = 1.12
SLOPE_Z = 1.85  # where the sloping end floors meet the end walls
TOP_Z = 2.55
TRUCK_Y = 2.9
POCKET = 1.62  # the hopper pockets lie within |y| < POCKET, clear of the wheels


def build(coll, M):
    b = Part("body")
    body, iron, wood = M["hopper_brown"], M["iron"], M["car_wood"]
    h = BODY_HALF
    w = 1.3  # outer half width of the sides

    # Underframe: centre sills, side sills, end sills and bolsters.
    for x in (-0.38, 0.38):
        b.block(body, x - 0.12, x + 0.12, -h, h, DECK_Z - 0.32, DECK_Z - 0.04)
    for s in (1, -1):
        b.block(body, *sorted((s * 1.1, s * w)), -h, h, DECK_Z - 0.22, DECK_Z)
        b.block(body, -w, w, *sorted((s * h, s * (h - 0.18))), DECK_Z - 0.34, DECK_Z)
        b.block(body, -1.1, 1.1, *sorted((s * (TRUCK_Y - 0.17), s * (TRUCK_Y + 0.17))),
                DECK_Z - 0.4, DECK_Z - 0.04)

    # Sides: trapezoids, the lower corners cut away where the end floors slope up.
    side = [(-h, TOP_Z), (h, TOP_Z), (h, SLOPE_Z), (h - 0.75, DECK_Z), (-(h - 0.75), DECK_Z), (-h, SLOPE_Z)]
    for s in (1, -1):
        b.prism(body, "X", side, *sorted((s * (w - 0.07), s * w)))
        # Top rail and outside stakes with iron feet.
        b.block(wood, *sorted((s * (w - 0.09), s * (w + 0.03))), -h, h, TOP_Z - 0.03, TOP_Z + 0.04)
        for k in range(7):
            y = -h + 0.25 + k * (2 * h - 0.5) / 6
            if abs(y) > h - 0.75:
                bottom = SLOPE_Z - (SLOPE_Z - DECK_Z) * (h - abs(y)) / 0.75 - 0.05
            else:
                bottom = DECK_Z - 0.2
            b.block(wood, *sorted((s * w, s * (w + 0.07))), y - 0.05, y + 0.05, bottom, TOP_Z)
            b.block(iron, *sorted((s * w, s * (w + 0.09))), y - 0.07, y + 0.07, bottom, bottom + 0.1)
        # End walls above the slope.
        b.block(body, -(w - 0.07), w - 0.07, *sorted((s * h, s * (h - 0.07))), SLOPE_Z, TOP_Z)
        b.block(wood, -(w + 0.03), w + 0.03, *sorted((s * (h + 0.02), s * (h - 0.09))), TOP_Z - 0.03, TOP_Z + 0.04)
        for x in (-0.8, 0.0, 0.8):
            b.block(wood, x - 0.05, x + 0.05, *sorted((s * h, s * (h + 0.06))), SLOPE_Z, TOP_Z)

    # Floor inside: sloping end sheets down to the pocket mouths, a ridge between them.
    floor = thick([(-(h - 0.07), SLOPE_Z), (-POCKET, DECK_Z + 0.02), (-0.12, DECK_Z + 0.02),
                   (0.0, DECK_Z + 0.35), (0.12, DECK_Z + 0.02), (POCKET, DECK_Z + 0.02),
                   (h - 0.07, SLOPE_Z)], 0.06)
    b.prism(wood, "X", floor, -(w - 0.07), w - 0.07)

    # Hopper pockets under the floor, with their drop doors and the operating shaft.
    for c in (-0.85, 0.85):
        top = [(-1.08, c - 0.75, DECK_Z - 0.05), (1.08, c - 0.75, DECK_Z - 0.05),
               (1.08, c + 0.75, DECK_Z - 0.05), (-1.08, c + 0.75, DECK_Z - 0.05)]
        bot = [(-0.75, c - 0.32, 0.5), (0.75, c - 0.32, 0.5), (0.75, c + 0.32, 0.5), (-0.75, c + 0.32, 0.5)]
        b.loft(body, [top, bot])
        b.block(iron, -0.8, 0.8, c - 0.36, c + 0.36, 0.44, 0.5)
        for x in (-0.78, 0.78):
            b.block(iron, x - 0.03, x + 0.03, c - 0.6, c + 0.38, 0.5, 0.95)
    b.cylinder(iron, "X", (0.0, 0.0, 0.62), 0.04, 2.5, 6)

    brake_wheel(b, M, -(h + 0.12), TOP_Z + 0.35)
    coupler(b, M, COUPLER_Y)
    coupler(b, M, -COUPLER_Y)
    obj = b.finish(coll)
    coupler_empties(coll, obj, COUPLER_Y, -COUPLER_Y)
    truck("front", TRUCK_Y, 0.42, 1.5, 1, coll, obj, M)
    truck("rear", -TRUCK_Y, 0.42, 1.5, 3, coll, obj, M)
