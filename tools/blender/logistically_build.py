"""Building parts shared by the generators: walls with gables, roofs, windows, doors,
chimneys, porches, fences, trestle bents. Coordinates follow README.md: metres, +Y is
the front (the side facing the street or the track), +Z is up, origin at ground level.

Wall faces are named '+Y', '-Y', '+X', '-X' for the way they look out. Positions along a
wall (`u`) are x for a wall facing ±Y and y for a wall facing ±X.
"""

import math

from logistically_blender import Part  # noqa: F401  (re-exported for generators)


def thick(points, t, down=(0.0, -1.0)):
    """Close a 2D polyline into a slab `t` thick, offset along `down`."""
    pts = list(points)
    return pts + [(u + down[0] * t, v + down[1] * t) for (u, v) in reversed(pts)]


def walls(p, mat, x0, x1, y0, y1, z0, eave, ridge=None, ridge_axis="X", t=0.15):
    """A solid block of walls, with gable triangles under a ridge along `ridge_axis`.

    The gable stops `t` below the ridge so it stays inside a roof of thickness `t` made
    by `gable_roof` with the same eave and ridge.
    """
    p.block(mat, x0, x1, y0, y1, z0, eave)
    if ridge is None:
        return
    if ridge_axis == "X":
        c = (y0 + y1) / 2
        p.prism(mat, "X", [(y0, eave), (c, ridge - t), (y1, eave)], x0, x1)
    else:
        c = (x0 + x1) / 2
        p.prism(mat, "Y", [(x0, eave), (c, ridge - t), (x1, eave)], y0, y1)


def gable_roof(p, mat, ridge_axis, a0, a1, s0, s1, eave, ridge, overhang=0.4, t=0.15):
    """A gable roof whose ridge runs along `ridge_axis` from a0 to a1 (put the gable
    overhang in a0, a1), over walls spanning s0..s1 across it, meeting the wall tops at
    `eave`. The eaves overhang the walls by `overhang`."""
    c = (s0 + s1) / 2
    half = (s1 - s0) / 2
    pitch = (ridge - eave) / half
    e = half + overhang
    ez = ridge - pitch * e
    prof = [(c - e, ez), (c, ridge), (c + e, ez), (c + e, ez - t), (c, ridge - t), (c - e, ez - t)]
    p.prism(mat, ridge_axis, prof, a0, a1)


def shed_roof(p, mat, x0, x1, y0, y1, z_high, z_low, t=0.12, low_side="+Y"):
    """A flat sloping roof slab over x0..x1, y0..y1, falling to `low_side`."""
    if low_side in ("+Y", "-Y"):
        hi_y, lo_y = (y0, y1) if low_side == "+Y" else (y1, y0)
        prof = [(hi_y, z_high), (lo_y, z_low), (lo_y, z_low - t), (hi_y, z_high - t)]
        p.prism(mat, "X", prof, x0, x1)
    else:
        hi_x, lo_x = (x0, x1) if low_side == "+X" else (x1, x0)
        prof = [(hi_x, z_high), (lo_x, z_low), (lo_x, z_low - t), (hi_x, z_high - t)]
        p.prism(mat, "Y", prof, y0, y1)


def hip_roof(p, mat, x0, x1, y0, y1, eave, apex, overhang=0.4):
    """A pyramid (hipped to a point) roof, solid down to the eave."""
    x0, x1, y0, y1 = x0 - overhang, x1 + overhang, y0 - overhang, y1 + overhang
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    base = [(x0, y0, eave), (x1, y0, eave), (x1, y1, eave), (x0, y1, eave)]
    p.loft(mat, [base, [(cx, cy, apex)] * 4])


def _slab(p, mat, face, wall, u0, u1, z0, z1, d0, d1):
    """A block on a wall face: u0..u1 along the wall, d0..d1 out from it."""
    s = 1 if face[0] == "+" else -1
    n0, n1 = sorted((wall + s * d0, wall + s * d1))
    if face[1] == "Y":
        p.block(mat, u0, u1, n0, n1, z0, z1)
    else:
        p.block(mat, n0, n1, u0, u1, z0, z1)


def window(p, M, face, wall, u, sill, w=0.85, h=1.35, frame="window_frame", muntins=True,
           shutters=None):
    """A framed sash window on a wall face, with a cross of glazing bars."""
    f = 0.08
    fr = M[frame]
    _slab(p, fr, face, wall, u - w / 2 - f, u + w / 2 + f, sill - f, sill + h + f, 0.0, 0.04)
    _slab(p, M["glass"], face, wall, u - w / 2, u + w / 2, sill, sill + h, 0.0, 0.055)
    _slab(p, fr, face, wall, u - w / 2 - f - 0.04, u + w / 2 + f + 0.04, sill - f - 0.05, sill - f,
          0.0, 0.09)
    if muntins:
        _slab(p, fr, face, wall, u - 0.025, u + 0.025, sill, sill + h, 0.0, 0.065)
        _slab(p, fr, face, wall, u - w / 2, u + w / 2, sill + h / 2 - 0.025, sill + h / 2 + 0.025,
              0.0, 0.065)
    if shutters is not None:
        for s in (-1, 1):
            a = u + s * (w / 2 + f + 0.02)
            _slab(p, M[shutters], face, wall, *sorted((a, a + s * w / 2)), sill - 0.02, sill + h + 0.02,
                  0.0, 0.035)


def door(p, M, face, wall, u, z0, w=0.95, h=2.1, mat="trim_brown", frame="window_frame",
         transom=False):
    """A plank door in a frame, standing on z0."""
    f = 0.08
    _slab(p, M[frame], face, wall, u - w / 2 - f, u + w / 2 + f, z0, z0 + h + f, 0.0, 0.035)
    _slab(p, M[mat], face, wall, u - w / 2, u + w / 2, z0, z0 + h, 0.0, 0.05)
    if transom:
        _slab(p, M["glass"], face, wall, u - w / 2, u + w / 2, z0 + h + f, z0 + h + f + 0.35, 0.0, 0.05)
        _slab(p, M[frame], face, wall, u - w / 2 - f, u + w / 2 + f, z0 + h + f + 0.35,
              z0 + h + 2 * f + 0.35, 0.0, 0.035)


def opening(p, M, face, wall, u, z0, w, h, depth=0.06, mat="doorway"):
    """A dark rectangle standing for an open doorway or a hole."""
    _slab(p, M[mat], face, wall, u - w / 2, u + w / 2, z0, z0 + h, 0.0, depth)


def sliding_door(p, M, face, wall, u, z0, w, h, mat, track="iron", boards=None):
    """A big sliding freight door hung from an iron track, with diagonal bracing."""
    _slab(p, M[mat], face, wall, u - w / 2, u + w / 2, z0, z0 + h, 0.0, 0.07)
    _slab(p, M[track], face, wall, u - w - 0.1, u + w / 2 + 0.1, z0 + h, z0 + h + 0.08, 0.0, 0.1)
    b = M[boards or "window_frame"]
    for zz in (z0 + 0.05, z0 + h / 2 - 0.06, z0 + h - 0.17):
        _slab(p, b, face, wall, u - w / 2, u + w / 2, zz, zz + 0.12, 0.0, 0.09)


def corner_boards(p, mat, x0, x1, y0, y1, z0, z1, w=0.14):
    for x in (x0, x1):
        for y in (y0, y1):
            p.block(mat, x - w / 2, x + w / 2, y - w / 2, y + w / 2, z0, z1)


def battens(p, mat, face, wall, u0, u1, z0, z1, spacing=0.6, w=0.06):
    u = u0 + spacing / 2
    while u < u1 - 0.05:
        _slab(p, mat, face, wall, u - w / 2, u + w / 2, z0, z1, 0.0, 0.03)
        u += spacing


def chimney(p, mat, x, y, z0, z1, w=0.55, d=None):
    d = d or w
    p.block(mat, x - w / 2, x + w / 2, y - d / 2, y + d / 2, z0, z1)
    p.block(mat, x - w / 2 - 0.06, x + w / 2 + 0.06, y - d / 2 - 0.06, y + d / 2 + 0.06, z1 - 0.15, z1)


def stovepipe(p, M, x, y, z0, z1, r=0.08):
    p.cylinder(M["iron"], "Z", (x, y, (z0 + z1) / 2), r, z1 - z0, 8)
    p.lathe(M["iron"], "Z", (x, y, 0), [(0.0, z1 - 0.02), (r * 2.4, z1 + 0.04), (0.0, z1 + 0.16)], 8)


def posts_row(p, mat, x0, x1, y, z0, z1, n, w=0.14):
    """n square posts evenly from x0 to x1 at y."""
    for k in range(n):
        x = x0 + (x1 - x0) * k / max(1, n - 1)
        p.block(mat, x - w / 2, x + w / 2, y - w / 2, y + w / 2, z0, z1)


def porch(p, M, x0, x1, y0, y1, deck_z, roof_z, roof_low, posts=4, deck="plank_light",
          post="window_frame", roof="shingle", rail=True, steps_u=None):
    """A front porch on the +Y side of a wall at y0: deck, posts, sloping roof, railing
    and steps at x = steps_u."""
    p.block(M[deck], x0, x1, y0, y1, deck_z - 0.15, deck_z)
    p.block(M["stone"], x0 + 0.1, x1 - 0.1, y0, y1 - 0.15, 0.0, deck_z - 0.15)
    yp = y1 - 0.15
    posts_row(p, M[post], x0 + 0.1, x1 - 0.1, yp, deck_z, roof_low - 0.05, posts)
    shed_roof(p, M[roof], x0 - 0.15, x1 + 0.15, y0, y1 + 0.3, roof_z, roof_low - 0.05, low_side="+Y")
    p.block(M[post], x0 - 0.05, x1 + 0.05, yp - 0.08, yp + 0.08, roof_low - 0.25, roof_low - 0.05)
    if steps_u is not None:
        steps(p, M[deck], steps_u - 0.7, steps_u + 0.7, y1, deck_z, "+Y")
    if rail:
        for (a, b) in _rail_spans(x0 + 0.1, x1 - 0.1, steps_u):
            p.beam(M[post], (a, yp, deck_z + 0.85), (b, yp, deck_z + 0.85), 0.07)


def _rail_spans(a, b, gap_at, gap=0.8):
    if gap_at is None:
        return [(a, b)]
    return [s for s in ((a, gap_at - gap), (gap_at + gap, b)) if s[1] - s[0] > 0.2]


def steps(p, mat, x0, x1, at, top_z, face, n=None, tread=0.28):
    """Steps going down from `top_z` away from a deck edge at `at` (y for ±Y faces)."""
    n = n or max(1, round(top_z / 0.19))
    rise = top_z / n
    s = 1 if face[0] == "+" else -1
    # The deck itself is the top step; each step below it is one rise lower.
    for k in range(n - 1):
        z1 = top_z - rise * (k + 1)
        a, b = sorted((at + s * tread * k, at + s * tread * (k + 1)))
        if face[1] == "Y":
            p.block(mat, x0, x1, a, b, 0.0, z1)
        else:
            p.block(mat, a, b, x0, x1, 0.0, z1)


def fence(p, mat, points, height=1.3, boards=3, spacing=2.4, post_w=0.12, board_w=0.05,
          board_h=0.14, closed=False, gaps=()):
    """A post-and-board fence along a path of (x, y) points.

    `gaps` lists segment indices to leave without boards (gateways).
    """
    pts = list(points) + ([points[0]] if closed else [])
    for i, (a, b) in enumerate(zip(pts, pts[1:])):
        ax, ay = a
        bx, by = b
        length = math.hypot(bx - ax, by - ay)
        n = max(1, round(length / spacing))
        for k in range(n + (0 if (closed or i < len(pts) - 2) else 1)):
            t = k / n
            x, y = ax + (bx - ax) * t, ay + (by - ay) * t
            p.block(mat, x - post_w / 2, x + post_w / 2, y - post_w / 2, y + post_w / 2, 0.0, height + 0.08)
        if i in gaps:
            continue
        for j in range(boards):
            z = height - 0.1 - j * (height - 0.3) / max(1, boards - 1)
            p.beam(mat, (ax, ay, z), (bx, by, z), board_w, board_h)


def bent(p, mat, x_half, y, z0, z1, w=0.22, batter=0.0, brace=True, cap=True, brace_w=0.08):
    """A timber trestle bent across X: two posts (battered outwards at the foot by
    `batter`), a cap beam and an X brace, at y."""
    pts = [(-x_half - batter, z0), (-x_half, z1)], [(x_half + batter, z0), (x_half, z1)]
    for (fx, fz), (tx, tz) in pts:
        p.beam(mat, (fx, y, fz), (tx, y, tz), w)
    if cap:
        p.block(mat, -x_half - w, x_half + w, y - w / 2, y + w / 2, z1, z1 + w)
    if brace:
        zb0, zb1 = z0 + 0.3, z1 - 0.1
        p.beam(mat, (-x_half - batter * 0.9, y + w / 2 + 0.03, zb0), (x_half, y + w / 2 + 0.03, zb1), brace_w, 0.18)
        p.beam(mat, (x_half + batter * 0.9, y - w / 2 - 0.03, zb0), (-x_half, y - w / 2 - 0.03, zb1), brace_w, 0.18)


def ladder(p, mat, x, y0, y1, z0, z1, width=0.45, rung=0.3, axis_face="Y"):
    """A ladder from (x, y0, z0) to (x, y1, z1), rails across X."""
    for dx in (-width / 2, width / 2):
        p.beam(mat, (x + dx, y0, z0), (x + dx, y1, z1), 0.05)
    n = int((z1 - z0) / rung)
    for k in range(1, n):
        t = k / n
        y = y0 + (y1 - y0) * t
        z = z0 + (z1 - z0) * t
        p.beam(mat, (x - width / 2, y, z), (x + width / 2, y, z), 0.035)


def recentre(obj):
    """Shift a finished object's geometry, and its children, so that its origin lies in
    the middle of the whole plan footprint. Returns the (dx, dy) that was subtracted;
    subtract it from any world position used afterwards (empties)."""
    import bpy

    bpy.context.view_layer.update()
    xs, ys = [], []

    def visit(o):
        if o.type == "MESH":
            for v in o.data.vertices:
                w = o.matrix_world @ v.co
                xs.append(w.x)
                ys.append(w.y)
        for c in o.children:
            visit(c)

    visit(obj)
    dx, dy = (max(xs) + min(xs)) / 2, (max(ys) + min(ys)) / 2
    for v in obj.data.vertices:
        v.co.x -= dx
        v.co.y -= dy
    for c in obj.children:
        c.location.x -= dx
        c.location.y -= dy
    obj.data.update()
    return dx, dy


def blob(p, mat, centre, rx, ry, rz, rng=None, segments=8, rings=4, jitter=0.0, flat_bottom=False):
    """A lumpy ellipsoid (tree crown, bush, boulder): `rings` latitude rings of
    `segments` points between two poles, each point pushed in or out by up to `jitter`
    (a fraction of the radius) using `rng` (a seeded random.Random). With `flat_bottom`
    the lower half is squashed onto the centre's height, for rocks sitting on ground."""
    cx, cy, cz = centre
    out = [[(cx, cy, cz - (0.0 if flat_bottom else rz))] * segments]
    for i in range(1, rings + 1):
        lat = -math.pi / 2 + math.pi * i / (rings + 1)
        ring = []
        for k in range(segments):
            a = 2 * math.pi * (k + 0.5 * (i % 2)) / segments
            j = 1.0 + (rng.uniform(-jitter, jitter) if rng and jitter else 0.0)
            z = rz * math.sin(lat)
            if flat_bottom and z < 0:
                z *= 0.15
            ring.append((cx + rx * j * math.cos(lat) * math.cos(a), cy + ry * j * math.cos(lat) * math.sin(a), cz + z * j))
        out.append(ring)
    out.append([(cx, cy, cz + rz)] * segments)
    p.loft(mat, out, cap_start=False, cap_end=False)
