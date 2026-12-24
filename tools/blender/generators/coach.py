"""Wooden passenger coach, about 1870: 50 ft body, open end platforms, clerestory roof
with duckbill ends, fourteen windows a side, four-wheel trucks.

Front (the A end) faces +Y. 18.0 m over couplers.
"""

from logistically_blender import Part, arc
from logistically_kit import brake_wheel, car_underframe, coupler, coupler_empties, truck

KEY = "coach"
CLASS = "PassengerCar"

BODY_HALF = 7.6
PLATFORM_END = 8.6
COUPLER_Y = 9.0
DECK_Z = 1.2
EAVE_Z = 3.35
TRUCK_Y = 5.9


def build(coll, M):
    b = Part("body")
    green, trim, iron = M["coach_green"], M["coach_trim"], M["iron"]
    plat, glass = M["coach_platform"], M["glass"]
    h = BODY_HALF
    car_underframe(b, M, 2 * PLATFORM_END, DECK_Z, plat, width=2.4, queenpost_y=2.2)
    b.block(green, -1.45, 1.45, -h, h, DECK_Z, EAVE_Z)

    for s in (1, -1):
        x0, x1 = sorted((s * 1.45, s * 1.47))
        b.block(trim, x0, x1, -h + 0.1, h - 0.1, 2.98, 3.2)  # letterboard
        b.block(trim, x0, x1, -h + 0.1, h - 0.1, 2.02, 2.07)  # belt rail
        for k in range(14):
            y = -6.5 + k * 1.0
            b.block(glass, x0, x1, y - 0.27, y + 0.27, 2.15, 2.85)
        # End doors with a window, facing the platforms.
        yd0, yd1 = sorted((s * h, s * (h + 0.02)))
        b.block(plat, -0.42, 0.42, yd0, yd1, DECK_Z + 0.05, 3.05)
        yg0, yg1 = sorted((s * (h + 0.02), s * (h + 0.03)))
        b.block(glass, -0.27, 0.27, yg0, yg1, 2.2, 2.85)
        for x in (-1.0, 1.0):
            b.block(glass, x - 0.17, x + 0.17, yg0, yg1, 2.2, 2.85)

        # Platform deck, railings, steps and the hand brake.
        p0, p1 = sorted((s * h, s * PLATFORM_END))
        b.block(plat, -1.3, 1.3, p0, p1, DECK_Z - 0.12, DECK_Z)
        ye = s * (PLATFORM_END - 0.06)
        for x in (-1.25, 1.25):
            b.beam(iron, (x, ye, DECK_Z), (x, ye, 2.2), 0.05)
            b.beam(iron, (x, s * h, 2.2), (x, ye, 2.2), 0.04)
            b.beam(iron, (x, ye, 2.2), (x * 0.36, ye, 2.2), 0.04)
            b.beam(iron, (x * 0.36, ye, DECK_Z), (x * 0.36, ye, 2.2), 0.04)
            for z in (0.55, 0.85):
                b.block(plat, *sorted((x * 0.85, x * 1.12)), *sorted((s * (h + 0.15), s * (h + 0.75))), z, z + 0.06)
            b.beam(iron, (x * 0.98, s * (h + 0.15), 0.55), (x * 0.98, s * (h + 0.15), DECK_Z - 0.12), 0.03)
            b.beam(iron, (x * 0.98, s * (h + 0.75), 0.55), (x * 0.98, s * (h + 0.75), DECK_Z - 0.12), 0.03)
        brake_wheel(b, M, s * (PLATFORM_END - 0.25), 2.25, x=-0.95 * s)

    # Lower roof, over the platforms too.
    lower = arc(0.0, EAVE_Z - 0.05, 1.6, 0.32, 180, 0, 8) + [(1.6, EAVE_Z - 0.1), (-1.6, EAVE_Z - 0.1)]
    b.prism(M["coach_roof"], "Y", lower, -PLATFORM_END - 0.05, PLATFORM_END + 0.05)
    # Clerestory with its small windows, and the upper roof.
    b.block(green, -0.72, 0.72, -h, h, EAVE_Z + 0.15, 3.98)
    for s in (1, -1):
        for k in range(14):
            y = -6.5 + k * 1.0
            b.block(glass, *sorted((s * 0.72, s * 0.74)), y - 0.25, y + 0.25, 3.66, 3.88)
    upper = arc(0.0, 3.96, 0.9, 0.18, 180, 0, 6) + [(0.9, 3.92), (-0.9, 3.92)]
    b.prism(M["coach_roof"], "Y", upper, -h - 0.1, h + 0.1)
    # Duckbill hoods sloping down from the clerestory over each platform.
    for s in (1, -1):
        ring_a = [(-0.9, s * (h + 0.1), 3.92), (0.9, s * (h + 0.1), 3.92), (0.9, s * (h + 0.1), 4.12),
                  (-0.9, s * (h + 0.1), 4.12)]
        ring_b = [(-0.9, s * PLATFORM_END, 3.55), (0.9, s * PLATFORM_END, 3.55),
                  (0.9, s * PLATFORM_END, 3.66), (-0.9, s * PLATFORM_END, 3.66)]
        b.loft(M["coach_roof"], [ring_a, ring_b])
        b.loft(green, [[(-0.72, s * h, EAVE_Z), (0.72, s * h, EAVE_Z), (0.72, s * h, 3.95), (-0.72, s * h, 3.95)],
                       [(-0.72, s * (PLATFORM_END - 0.05), EAVE_Z), (0.72, s * (PLATFORM_END - 0.05), EAVE_Z),
                        (0.72, s * (PLATFORM_END - 0.05), 3.58), (-0.72, s * (PLATFORM_END - 0.05), 3.58)]])
    # Stove smokejack.
    b.cylinder(iron, "Z", (0.95, -6.6, 3.75), 0.08, 0.7, 8)
    b.lathe(iron, "Z", (0.95, -6.6, 0), [(0.0, 4.08), (0.16, 4.12), (0.0, 4.22)], 8)

    coupler(b, M, COUPLER_Y)
    coupler(b, M, -COUPLER_Y)
    body = b.finish(coll)
    coupler_empties(coll, body, COUPLER_Y, -COUPLER_Y)
    truck("front", TRUCK_Y, 0.46, 2.0, 1, coll, body, M, frame_mat=M["coach_platform"])
    truck("rear", -TRUCK_Y, 0.46, 2.0, 3, coll, body, M, frame_mat=M["coach_platform"])
