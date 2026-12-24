"""Wooden caboose, about 1870: short body with a cupola for the conductor, open end
platforms with railings and steps, small windows, a stove, marker lamps at the rear.

Front faces +Y; the rear (-Y) carries the marker lamps and the stove. 9.4 m over
couplers. Hand brakes on both platforms.
"""

from logistically_blender import Part, empty
from logistically_build import window
from logistically_kit import brake_wheel, car_underframe, coupler, coupler_empties, truck

KEY = "caboose"
CLASS = "FreightCar"

BODY_HALF = 3.55
PLATFORM_END = 4.3
COUPLER_Y = 4.7
DECK_Z = 1.15
EAVE_Z = 3.15
CUPOLA_TOP = 4.15
TRUCK_Y = 2.55


def build(coll, M):
    b = Part("body")
    red, iron, trim = M["caboose_red"], M["iron"], M["window_frame"]
    plat, roof = M["coach_platform"], M["freight_roof"]
    h = BODY_HALF
    car_underframe(b, M, 2 * PLATFORM_END, DECK_Z, plat, width=2.4, queenpost_y=1.0)
    b.block(red, -1.3, 1.3, -h, h, DECK_Z, EAVE_Z)
    for s in (1, -1):
        x0 = s * 1.3
        b.block(trim, *sorted((x0, s * 1.33)), -h, h, DECK_Z, DECK_Z + 0.1)
        b.block(trim, *sorted((x0, s * 1.33)), -h, h, EAVE_Z - 0.1, EAVE_Z)
        for y in (-h + 0.05, h - 0.05):
            b.block(trim, *sorted((x0, s * 1.34)), y - 0.06, y + 0.06, DECK_Z, EAVE_Z)
        face = "+X" if s > 0 else "-X"
        for y in (-2.3, -0.9, 0.9, 2.3):
            window(b, M, face, x0, y, 2.05, w=0.5, h=0.65, muntins=False)
        # End doors facing the platforms.
        yd0, yd1 = sorted((s * h, s * (h + 0.04)))
        b.block(plat, -0.42, 0.42, yd0, yd1, DECK_Z + 0.05, 2.95)
        b.block(M["glass"], -0.25, 0.25, *sorted((s * (h + 0.04), s * (h + 0.05))), 2.15, 2.75)
        # Platforms, railings, steps, brake wheels.
        p0, p1 = sorted((s * h, s * PLATFORM_END))
        b.block(plat, -1.3, 1.3, p0, p1, DECK_Z - 0.12, DECK_Z)
        ye = s * (PLATFORM_END - 0.06)
        for x in (-1.25, 1.25):
            b.beam(iron, (x, ye, DECK_Z), (x, ye, 2.15), 0.05)
            b.beam(iron, (x, s * h, 2.15), (x, ye, 2.15), 0.04)
            b.beam(iron, (x, ye, 2.15), (x * 0.4, ye, 2.15), 0.04)
            b.beam(iron, (x * 0.4, ye, DECK_Z), (x * 0.4, ye, 2.15), 0.04)
            for z in (0.55, 0.85):
                b.block(plat, *sorted((x * 0.85, x * 1.12)), *sorted((s * (h + 0.1), s * (h + 0.6))), z, z + 0.06)
            b.beam(iron, (x * 0.98, s * (h + 0.1), 0.55), (x * 0.98, s * (h + 0.1), DECK_Z - 0.12), 0.03)
            b.beam(iron, (x * 0.98, s * (h + 0.6), 0.55), (x * 0.98, s * (h + 0.6), DECK_Z - 0.12), 0.03)
        brake_wheel(b, M, s * (PLATFORM_END - 0.3), 2.25, x=-0.95 * s)

    # Low gable roof over body and platforms, with a roof walk.
    r = [(-1.5, EAVE_Z - 0.05), (1.5, EAVE_Z - 0.05), (1.5, EAVE_Z + 0.02), (0.0, EAVE_Z + 0.25), (-1.5, EAVE_Z + 0.02)]
    b.prism(roof, "Y", r, -PLATFORM_END - 0.05, PLATFORM_END + 0.05)
    b.block(M["car_wood"], -0.25, 0.25, -PLATFORM_END, PLATFORM_END, EAVE_Z + 0.23, EAVE_Z + 0.28)

    # Cupola with windows all round and its own roof.
    cx, cy = 0.85, 0.95
    b.block(red, -cx, cx, -cy, cy, EAVE_Z + 0.1, CUPOLA_TOP - 0.05)
    for s in (1, -1):
        b.block(M["glass"], *sorted((s * cx, s * (cx + 0.02))), -0.65, 0.65, EAVE_Z + 0.5, CUPOLA_TOP - 0.25)
        b.block(trim, *sorted((s * cx, s * (cx + 0.03))), -0.04, 0.04, EAVE_Z + 0.5, CUPOLA_TOP - 0.25)
        b.block(M["glass"], -0.55, 0.55, *sorted((s * cy, s * (cy + 0.02))), EAVE_Z + 0.5, CUPOLA_TOP - 0.25)
    cr = [(-cx - 0.2, CUPOLA_TOP - 0.08), (cx + 0.2, CUPOLA_TOP - 0.08), (cx + 0.2, CUPOLA_TOP - 0.02),
          (0.0, CUPOLA_TOP + 0.18), (-cx - 0.2, CUPOLA_TOP - 0.02)]
    b.prism(roof, "Y", cr, -cy - 0.2, cy + 0.2)

    # Stove smokejack near the rear.
    b.cylinder(iron, "Z", (-0.7, -2.6, EAVE_Z + 0.4), 0.08, 0.8, 8)
    b.lathe(iron, "Z", (-0.7, -2.6, 0), [(0.0, EAVE_Z + 0.78), (0.18, EAVE_Z + 0.83), (0.0, EAVE_Z + 0.95)], 8)

    # Marker lamps on brackets at the rear corners.
    lamps = []
    for s in (1, -1):
        x = s * 1.42
        b.block(iron, *sorted((s * 1.3, x)), -h - 0.05, -h + 0.05, 2.55, 2.6)
        b.block(iron, x - 0.1, x + 0.1, -h - 0.12, -h + 0.08, 2.6, 2.88)
        b.cylinder(M["lens_red"], "Y", (x, -h - 0.13, 2.74), 0.06, 0.02, 8)
        lamps.append((x, -h - 0.14, 2.74))

    coupler(b, M, COUPLER_Y)
    coupler(b, M, -COUPLER_Y)
    body = b.finish(coll)
    coupler_empties(coll, body, COUPLER_Y, -COUPLER_Y)
    for k, at in enumerate(lamps):
        empty("lamp_rear" if k == 0 else "lamp_rear_left", at, coll, parent=body, size=0.3,
              display="SINGLE_ARROW")
    truck("front", TRUCK_Y, 0.42, 1.5, 1, coll, body, M)
    truck("rear", -TRUCK_Y, 0.42, 1.5, 3, coll, body, M)
