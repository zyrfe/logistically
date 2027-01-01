"""Railway parts shared by the generators: palette, wheelsets, trucks, couplers,
underframes and the reference track. Coordinates follow README.md: metres, +Y is the
front, +Z is up, origin on the track centreline at top of rail.
"""

import math

from logistically_blender import (
    COUPLER_HEIGHT,
    GAUGE,
    Part,
    empty,
    material,
    reference_collection,
)

WHEEL_BACK = 0.68
"""x of the back (flange side) face of each wheel; back-to-back is 1.36 m."""
WHEEL_FACE = 0.81
"""x of the outer face of each wheel."""
RAIL_X = GAUGE / 2 + 0.036
"""x of each rail's centreline (rail head 72 mm wide)."""


def palette():
    """The shared flat materials. Call after `new_scene`."""
    spec = {
        "iron": ("#262626", 0.7),
        "wheel": ("#2b2b2b", 0.55),
        "russia_iron": ("#5f6f7d", 0.45),
        "brass": ("#c8a040", 0.35),
        "loco_red": ("#8e2b1d", 0.6),
        "wheel_red": ("#a0301f", 0.6),
        "steel": ("#a4aab0", 0.35),
        "glass": ("#28323c", 0.2),
        "lamp_lens": ("#f0d890", 0.25),
        "wood": ("#8a6a45", 0.9),
        "log_end": ("#c0a070", 0.9),
        "freight_red": ("#7a2e20", 0.8),
        "freight_roof": ("#4b4642", 0.85),
        "car_wood": ("#6a5038", 0.9),
        "coach_green": ("#2f4a34", 0.55),
        "coach_trim": ("#c4a35a", 0.5),
        "coach_roof": ("#3c3a37", 0.8),
        "coach_platform": ("#4a3424", 0.85),
        "depot_wall": ("#c9a25a", 0.85),
        "depot_trim": ("#5a3a22", 0.8),
        "shingle": ("#5b4b42", 0.9),
        "brick": ("#8a4a36", 0.9),
        "stone": ("#8d887c", 0.95),
        "window_frame": ("#e6dfcc", 0.7),
        "canvas": ("#d8d0b8", 0.95),
        "canvas_shade": ("#3a332a", 0.95),
        "rope": ("#a89a78", 0.95),
        "tank_wood": ("#7a5638", 0.9),
        "timber": ("#5e4632", 0.9),
        "signal_white": ("#e8e4da", 0.7),
        "signal_red": ("#b0261c", 0.6),
        "lens_red": ("#c43a2a", 0.25),
        "lens_green": ("#3a8a4a", 0.25),
        "reference": ("#9a9aa6", 0.9),
        # Added with the second batch (stations, towns, industry, handling).
        "hopper_brown": ("#53382a", 0.85),
        "tank_black": ("#1d1d1f", 0.5),
        "caboose_red": ("#963223", 0.7),
        "paint_white": ("#e4dfd2", 0.8),
        "paint_cream": ("#d8c69c", 0.8),
        "paint_green": ("#9fae92", 0.8),
        "trim_green": ("#34462f", 0.7),
        "trim_brown": ("#4a3121", 0.75),
        "weathered": ("#857a6c", 0.95),
        "weathered_dark": ("#5e554b", 0.95),
        "roof_tin": ("#6c6f70", 0.6),
        "tarpaper": ("#3b3a38", 0.95),
        "earth": ("#7a6a50", 1.0),
        "gravel": ("#8e877b", 1.0),
        "coal": ("#1c1c1c", 0.8),
        "firebrick": ("#9c5236", 0.9),
        "soot": ("#2e2a27", 0.95),
        "sheet_iron": ("#4b4e50", 0.55),
        "belt": ("#2a2622", 0.9),
        "sawdust": ("#c9a873", 1.0),
        "plank_light": ("#a08260", 0.9),
        "horse_bay": ("#5c3a24", 0.8),
        "horse_dark": ("#2c211a", 0.8),
        "harness": ("#24201c", 0.7),
        "doorway": ("#1e1a16", 1.0),
        # Added with the third batch (landscape and civil works).
        "foliage_conifer": ("#2c4630", 0.95),
        "foliage_pine": ("#3b5433", 0.95),
        "foliage": ("#4b6930", 0.95),
        "foliage_light": ("#637a37", 0.95),
        "bush": ("#5d6c3a", 1.0),
        "bark": ("#4b3b2d", 0.95),
        "rock": ("#827d73", 0.95),
        "water": ("#3d5866", 0.2),
        "insulator": ("#5e9a88", 0.3),
        # Added with the fourth batch (scenery, clearing and blasting, work sites).
        "foliage_conifer_light": ("#3d5c38", 0.95),
        "foliage_fir_light": ("#3f5e44", 0.95),
        "foliage_pine_light": ("#546f3f", 0.95),
        "foliage_oak": ("#5a6a2c", 0.95),
        "foliage_oak_dark": ("#364520", 0.95),
        "foliage_birch": ("#839a45", 0.95),
        "foliage_spring": ("#6d8838", 0.95),
        "foliage_dead": ("#8a7444", 1.0),
        "bark_pine": ("#96583a", 0.95),
        "bark_birch": ("#d6d0c0", 0.85),
        # Trees of the northern, southern and western forests.
        "foliage_spruce": ("#263d33", 0.95),
        "foliage_spruce_light": ("#38543f", 0.95),
        "foliage_redwood": ("#2f4a2b", 0.95),
        "foliage_redwood_light": ("#48673a", 0.95),
        "foliage_cypress": ("#4a6338", 0.95),
        "foliage_cypress_light": ("#6f8a4c", 0.95),
        "foliage_longleaf": ("#40602f", 0.95),
        "foliage_longleaf_light": ("#64843f", 0.95),
        "foliage_live_oak": ("#2b3b20", 0.95),
        "foliage_live_oak_light": ("#465a2d", 0.95),
        "foliage_scrub_oak": ("#4f5b41", 0.95),
        "foliage_scrub_oak_light": ("#768259", 0.95),
        "foliage_brush": ("#474b2e", 0.95),
        "foliage_brush_light": ("#6c7044", 0.95),
        "foliage_palmetto": ("#3d592c", 0.9),
        "foliage_palmetto_light": ("#64823f", 0.9),
        "foliage_juniper": ("#2f463c", 0.95),
        "foliage_juniper_light": ("#4b6655", 0.95),
        "frond_dead": ("#96805a", 1.0),
        "moss_grey": ("#959b87", 1.0),
        "bark_redwood": ("#85492f", 0.95),
        "bark_redwood_dark": ("#643524", 0.95),
        "bark_cypress": ("#83746a", 0.95),
        "bark_cypress_dark": ("#665a50", 0.95),
        "bark_palm": ("#7c7061", 0.95),
        "bark_manzanita": ("#7e3b28", 0.8),
        "bark_juniper": ("#876d59", 0.95),
        "bark_juniper_dark": ("#665040", 0.95),
        "bush_dark": ("#445330", 1.0),
        "scrub_dry": ("#b39f62", 1.0),
        "scrub_dry_dark": ("#8a7a4a", 1.0),
        "grass": ("#6c8540", 1.0),
        "grass_dry": ("#a89d5c", 1.0),
        "reed_head": ("#5a3b22", 1.0),
        "fern": ("#5a8038", 1.0),
        "blossom_pale": ("#ecdfd6", 0.9),
        "blossom_yellow": ("#e6bd2c", 0.9),
        "blossom_white": ("#f2efe4", 0.9),
        "blossom_purple": ("#8a5cab", 0.9),
        "rock_light": ("#a39d8f", 0.95),
        "rock_brown": ("#6b5f51", 0.95),
        "moss": ("#6e7a42", 1.0),
        "earth_dark": ("#5c4c38", 1.0),
        "skin": ("#b98864", 0.8),
        "cloth_blue": ("#44546a", 0.95),
        "cloth_shirt": ("#c2b593", 0.95),
        "cloth_red": ("#8f3f30", 0.95),
        "felt": ("#33291f", 0.95),
        "flag_red": ("#d4281c", 0.7),
        "flame": ("#f08a24", 0.6),
        "rail_rust": ("#7b5138", 0.7),
    }
    return {name: material(name, hx, rough) for name, (hx, rough) in spec.items()}


# ---------------------------------------------------------------------------------------
# Wheels and trucks
# ---------------------------------------------------------------------------------------


def _wheel_profile(radius, side):
    """(radius, x) points for one wheel, from the back face to the outer face."""
    flange = radius + 0.028
    pts = [
        (0.0, WHEEL_BACK),
        (flange, WHEEL_BACK),
        (flange, WHEEL_BACK + 0.022),
        (radius, WHEEL_BACK + 0.04),
        (radius * 0.975, WHEEL_FACE),
        (0.0, WHEEL_FACE),
    ]
    return [(r, side * x) for (r, x) in pts]


def wheelset(name, radius, axle_y, collection, parent, M, segments=16, journals=True):
    """A plain wheelset (two disc wheels on an axle), origin on the axle centre.

    The origin's height above top of rail is the wheel radius, so the game can spin it
    at speed / height about its local X axis.
    """
    p = Part(name)
    for side in (1, -1):
        p.lathe(M["wheel"], "X", (0, 0, 0), _wheel_profile(radius, side), segments)
    reach = 1.0 if journals else WHEEL_FACE
    p.cylinder(M["iron"], "X", (0, 0, 0), 0.065, 2 * reach, 8)
    return p.finish(collection, (0, axle_y, radius), parent)


def driver_wheelset(name, radius, axle_y, collection, parent, M, crank_angle=0.0):
    """A spoked driving wheelset: black tyres, red spoked centres, crank pins."""
    p = Part(name)
    spokes = 14
    for side in (1, -1):
        p.lathe(M["wheel"], "X", (0, 0, 0), _wheel_profile(radius, side), 24)
        face = side * WHEEL_FACE
        out = side * (WHEEL_FACE + 0.035)
        # Rim of the wheel centre, just inside the tyre.
        rim_in, rim_out = radius - 0.12, radius - 0.07
        p.lathe(
            M["wheel_red"], "X", (0, 0, 0),
            [(rim_in, face), (rim_out, face), (rim_out, out), (rim_in, out)],
            24, wrap=True,
        )
        # Hub and spokes.
        p.cylinder(M["wheel_red"], "X", (side * (WHEEL_FACE + 0.03), 0, 0), 0.17, 0.08, 12)
        for k in range(spokes):
            a = 2 * math.pi * k / spokes
            c, s = math.cos(a), math.sin(a)
            x = side * (WHEEL_FACE + 0.018)
            p.beam(M["wheel_red"], (x, 0.15 * c, 0.15 * s), (x, (rim_in + 0.01) * c, (rim_in + 0.01) * s),
                   0.055, 0.035, up=(1, 0, 0))
        # Counterweight opposite the crank, and the crank pin.
        a = math.radians(crank_angle if side > 0 else crank_angle + 90)
        cw = [(side * WHEEL_FACE, (rim_in - 0.02) * math.cos(a + math.pi + d), (rim_in - 0.02) * math.sin(a + math.pi + d))
              for d in (-0.55, -0.3, 0.0, 0.3, 0.55)]
        cw_in = [(x, 0.3 * y / (rim_in - 0.02), 0.3 * z / (rim_in - 0.02)) for (x, y, z) in reversed(cw)]
        ring_a = cw + cw_in
        ring_b = [(x + side * 0.04, y, z) for (x, y, z) in ring_a]
        p.loft(M["wheel_red"], [ring_a, ring_b])
        pin = (side * (WHEEL_FACE + 0.08), 0.3 * math.cos(a), 0.3 * math.sin(a))
        p.cylinder(M["iron"], "X", pin, 0.05, 0.12, 8)
    p.cylinder(M["iron"], "X", (0, 0, 0), 0.09, 2 * WHEEL_BACK, 10)
    return p.finish(collection, (0, axle_y, radius), parent, sharp_angle=30)


def truck(suffix, pivot_y, radius, wheelbase, first_axle, collection, body, M,
          frame_mat=None, segments=14):
    """A four-wheel truck (bogie) with archbar side frames.

    Makes the `pivot_<suffix>` empty on the centreline at top of rail, the
    `bogie_<suffix>` mesh as its child, and two `wheelset_<n>` children of the bogie.
    """
    frame_mat = frame_mat or M["iron"]
    pivot = empty(f"pivot_{suffix}", (0, pivot_y, 0), collection, parent=body, size=0.6,
                  display="ARROWS")
    t = Part(f"bogie_{suffix}")
    half = wheelbase / 2 + 0.42
    top = radius + 0.24
    # Bolster, across the truck, carrying the body's centre plate.
    t.block(frame_mat, -1.08, 1.08, -0.17, 0.17, radius + 0.02, top + 0.06)
    t.block(M["iron"], -0.25, 0.25, -0.25, 0.25, top + 0.06, top + 0.1)
    for side in (1, -1):
        x0, x1 = sorted((side * 0.92, side * 1.04))
        profile = [(-half, top), (half, top), (half, radius - 0.04),
                   (0.45, max(0.22, radius - 0.18)), (-0.45, max(0.22, radius - 0.18)),
                   (-half, radius - 0.04)]
        t.prism(frame_mat, "X", profile, x0, x1)
        # Springs under the bolster end.
        t.block(M["iron"], *sorted((side * 0.9, side * 1.06)), -0.13, 0.13,
                max(0.22, radius - 0.18), radius + 0.02)
        for ay in (-wheelbase / 2, wheelbase / 2):
            t.block(M["iron"], *sorted((side * 0.86, side * 1.08)), ay - 0.15, ay + 0.15,
                    radius - 0.13, radius + 0.14)
    bogie = t.finish(collection, (0, pivot_y, 0), parent=pivot)
    for i, ay in enumerate((wheelbase / 2, -wheelbase / 2)):
        wheelset(f"wheelset_{first_axle + i}", radius, pivot_y + ay, collection, bogie, M,
                 segments)
    return pivot


# ---------------------------------------------------------------------------------------
# Couplers and underframes
# ---------------------------------------------------------------------------------------


def coupler(part, M, face_y, reach=0.45):
    """Link-and-pin drawhead geometry ending at `face_y` (positive is the front)."""
    side = 1 if face_y > 0 else -1
    z = COUPLER_HEIGHT
    y0, y1 = sorted((face_y, face_y - side * reach))
    part.block(M["iron"], -0.14, 0.14, y0, y1, z - 0.11, z + 0.11)
    part.block(M["iron"], -0.1, 0.1, *sorted((face_y, face_y - side * 0.05)), z - 0.14, z + 0.14)


def coupler_empties(collection, body, front_y, rear_y):
    """The `coupler_front` and `coupler_rear` attachment points, at coupler height."""
    for name, y in (("coupler_front", front_y), ("coupler_rear", rear_y)):
        empty(name, (0, y, COUPLER_HEIGHT), collection, parent=body, size=0.3,
              display="SINGLE_ARROW")


def car_underframe(part, M, length, deck_z, frame_mat, width=2.5, queenpost_y=1.25):
    """Sills, end beams, and the queenpost truss rods of a wooden car."""
    h = length / 2
    part.block(frame_mat, -width / 2, width / 2, -h, h, deck_z - 0.28, deck_z)
    for side in (1, -1):
        y0, y1 = sorted((side * h, side * (h - 0.16)))
        part.block(frame_mat, -1.3, 1.3, y0, y1, deck_z - 0.36, deck_z)
    qy, qz = queenpost_y, 0.5
    for x in (-0.95, -0.35, 0.35, 0.95):
        pts = [(x, -(h - 0.4), deck_z - 0.26), (x, -qy, qz), (x, qy, qz), (x, h - 0.4, deck_z - 0.26)]
        for a, b in zip(pts, pts[1:]):
            part.beam(M["iron"], a, b, 0.035)
    for y in (-qy, qy):
        part.block(M["iron"], -1.0, 1.0, y - 0.04, y + 0.04, qz - 0.02, deck_z - 0.27)


def brake_wheel(part, M, y, z_top, x=0.0):
    """A hand-brake staff and wheel standing up at one end of a car."""
    part.cylinder(M["iron"], "Z", (x, y, z_top - 0.6), 0.025, 1.2, 6)
    part.lathe(M["iron"], "Z", (x, y, z_top),
               [(0.2, -0.02), (0.24, -0.02), (0.24, 0.02), (0.2, 0.02)], 12, wrap=True)
    part.beam(M["iron"], (x - 0.22, y, z_top), (x + 0.22, y, z_top), 0.025)
    part.beam(M["iron"], (x, y - 0.22, z_top), (x, y + 0.22, z_top), 0.025)


# ---------------------------------------------------------------------------------------
# Reference (never exported)
# ---------------------------------------------------------------------------------------


def reference_track(M, length):
    """Rails and ties around the origin, top of rail at z = 0, in the Reference collection."""
    coll = reference_collection()
    p = Part("REF_track")
    h = length / 2 + 2.0
    for side in (1, -1):
        p.block(M["reference"], side * RAIL_X - 0.036, side * RAIL_X + 0.036, -h, h, -0.14, 0.0)
    y = -h + 0.3
    while y < h:
        p.block(M["reference"], -1.3, 1.3, y - 0.1, y + 0.1, -0.32, -0.14)
        y += 0.6
    p.finish(coll)


def reference_person(M, x, ground_z=0.0):
    """A 1.75 m stand-in person for judging scale, in the Reference collection."""
    coll = reference_collection()
    p = Part("REF_person_1.75m")
    p.block(M["reference"], x - 0.22, x + 0.22, -0.13, 0.13, ground_z, ground_z + 1.5)
    p.lathe(M["reference"], "Z", (x, 0, ground_z + 1.5), [(0.0, 0.0), (0.11, 0.05), (0.11, 0.2), (0.0, 0.25)], 8)
    p.finish(coll)
