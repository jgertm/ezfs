"""The Cessna 172S as a model description.

`build(airframe)` is a pure function from the parsed airframe.toml to the
plain-data description documented in tools/blender/ezfs_blender/
description.py. Everything is in the station frame, in the airframe file's
units (inches): x is the fuselage station (aft), y the butt line (right),
z the waterline (up).

Every dimension comes from airframe.toml, which records its source. What
is left in this file is shape: how many points, how round a tip is.
"""

import bisect
import functools
import math

from ezfs_blender import geometry as g

FORWARD = (-1.0, 0.0, 0.0)
AFT = (1.0, 0.0, 0.0)
RIGHT = (0.0, 1.0, 0.0)
LEFT = (0.0, -1.0, 0.0)
UP = (0.0, 0.0, 1.0)
DOWN = (0.0, 0.0, -1.0)


def tan(degrees):
    return math.tan(math.radians(degrees))


def piece(material, mesh):
    return {"material": material, **mesh}


def mirror_point(p):
    return (p[0], -p[1], p[2])


def mirror_pieces(pieces):
    return [{**p, **g.mirrored(p)} for p in pieces]


def articulation(airframe, name, axis):
    """The articulation record of part `name`: its entry in airframe.toml plus the hinge axis."""
    return {**airframe["parts"][name], "axis": axis}


def part(name, pivot, meshes, parent=None, articulation=None):
    return {"name": name, "parent": parent, "pivot": pivot, "meshes": meshes, "articulation": articulation}


# --- fuselage ------------------------------------------------------------

# Segments around one side of the fuselage, keel to crown: belly, accent
# stripe, trim stripe, side up to the window sill, everything above it.
BANDS = [8, 2, 1, 3, 11]
BELLY, ACCENT, TRIM, SIDE, UPPER = range(5)

# How far a window or a joint lies outside the faceted skin, inches.
PROUD = 0.2


# How far the smooth outline can lie from a measurement, inches. The
# drawing gives 0.1 in at best.
MEASURED_WITHIN = 0.15

# The last of the sections that belong to the round nose of the cowl.
NOSE = 5


def fuselage_curves(airframe):
    """Functions of fuselage station for the outline of the fuselage."""
    profile, shoulder, glazing = (airframe["fuselage"][k] for k in ("profile", "shoulder", "glazing"))
    fixed = lambda points: tuple(map(tuple, points))
    return curves_of(
        fixed(profile["sections"]), tuple(profile["creases"]), shoulder["wl"], fixed(shoulder["half_width"]),
        fixed(glazing["sill"]),
    )


@functools.lru_cache(maxsize=None)
def curves_of(sections, creases, shoulder_wl, shoulder, sill):
    """`section(fs)` gives the greatest half width of the skin, its waterline,
    the sill, and three quarter ellipses of more or less squareness as
    (height, exponent): the belly, the wall up to the sill, and what is above.
    """
    def column(i, tolerance=MEASURED_WITHIN, breaks=()):
        points = [(s[0], s[i]) for s in sections]
        # The nose turns too tightly to be smoothed with the rest.
        nose, fair_from, fair_to = g.smooth_curve(points), sections[NOSE][0], sections[NOSE + 2][0]
        ends = [fair_from, *breaks, points[-1][0]]
        pieces = [g.fair_curve(tuple(p for p in points if a <= p[0] <= b), tolerance) for a, b in zip(ends, ends[1:])]

        def at(fs):
            faired = pieces[bisect.bisect_right(breaks, fs)](fs)
            return g.lerp(nose(fs), faired, g.smooth_step(fair_from, fair_to, fs)) if fs < fair_to else faired

        return at

    top, bottom, half_width, z_mid = column(1, breaks=creases), column(2), column(3), column(4)
    squareness, line = column(5, 0.1), g.fair_curve(shoulder, 0.05)
    first, last = shoulder[0][0], shoulder[-1][0]

    @functools.lru_cache(maxsize=None)
    def section(fs):
        half, mid, n = half_width(fs), z_mid(fs), squareness(fs)
        up, down, step = top(fs) - mid, mid - bottom(fs), min(max(g.polyline(sill, fs), mid), top(fs))
        if not first < fs < last:
            return half, mid, step, (down, n), (up, n), (up, n)
        width = lambda z, height, n: (1.0 - ((z - mid) / height) ** n) ** (1.0 / n)
        # The wall goes on under the windshield as if the cowl did.
        share = g.smooth_step(first, first + 10.0, fs) * (1.0 - g.smooth_step(last - 10.0, last, fs))
        shoulder_width = g.lerp(width(shoulder_wl, up, n), line(fs) / half, share)
        wall = (shoulder_wl - mid) / (1.0 - shoulder_width ** n) ** (1.0 / n)
        # What is above rises to the top from the width of the wall at the sill.
        step = min(step, mid + 0.95 * min(up, wall))
        at_sill, share_up = width(step, wall, n), (step - mid) / up
        lo, hi = 1.2, 9.0
        for _ in range(40):
            m = (lo + hi) / 2
            lo, hi = (m, hi) if at_sill ** m + share_up ** m > 1.0 else (lo, m)
        return half, mid, step, (down, n), (wall, n), (up, lo)

    return {"section": section, "bottom": bottom, "creases": creases}


def quarter(section, wl):
    """The part of a section that a waterline is in: (height, exponent)."""
    half, mid, sill, belly, wall, above = section
    return belly if wl < mid else wall if wl <= sill else above


def angle_at(part, rise):
    height, n = part
    return math.degrees(math.asin(min(1.0, rise / height) ** (n / 2.0)))


def fuselage_section(curves, fs):
    """The fuselage section at a station, as a function of the angle from keel (-90) to crown (90): (BL, WL)."""
    half, mid, sill, belly, wall, above = curves["section"](fs)
    below_sill, above_sill = angle_at(wall, sill - mid), angle_at(above, sill - mid)

    def at(theta):
        if theta <= below_sill:
            height, n = belly if theta < 0.0 else wall
        else:
            height, n = above
            theta = g.lerp(above_sill, 90.0, (theta - below_sill) / (90.0 - below_sill))
        c, s = math.cos(math.radians(theta)), math.sin(math.radians(theta))
        return half * abs(c) ** (2.0 / n), mid + math.copysign(height * abs(s) ** (2.0 / n), s)

    return at


def fuselage_theta(curves, fs, wl):
    """The inverse of `fuselage_section` in the waterline."""
    section = curves["section"](fs)
    half, mid, sill, belly, wall, above = section
    if wl < mid:
        return -angle_at(belly, mid - wl)
    if wl <= sill:
        return angle_at(wall, wl - mid)
    below_sill, above_sill = angle_at(wall, sill - mid), angle_at(above, sill - mid)
    return g.lerp(below_sill, 90.0, (angle_at(above, wl - mid) - above_sill) / (90.0 - above_sill))


def fuselage_half_width(airframe, fs, wl):
    """The butt line of the fuselage skin at a station and height."""
    curves = fuselage_curves(airframe)
    return fuselage_section(curves, fs)(fuselage_theta(curves, fs, wl))[0]


def with_skin_normals(curves, mesh, faces):
    """`mesh` with the normals of the smooth skin on its first `faces` faces.

    Normals that Blender finds from faces of unequal size are uneven, and
    show as ripples in what the skin mirrors.
    """
    part_of = lambda section, wl, reach: section[3] if wl < section[1] else section[4 if reach else 5]

    def outside(fs, y, z, under):
        """The equation of a part of the section: 1 on the skin, more outside."""
        section = curves["section"](fs)
        height, n = part_of(section, z, under)
        return abs(y / section[0]) ** n + abs((z - section[1]) / height) ** n

    @functools.lru_cache(maxsize=None)
    def normal(point, side, under):
        fs, y, z = point
        section = curves["section"](fs)
        height, n = part_of(section, z, under)
        # At a crease, each face takes the slope of its own side.
        before, after = (0.0 if fs in curves["creases"] and side * s < 0 else 0.05 for s in (-1, 1))
        along = (outside(fs + after, y, z, under) - outside(fs - before, y, z, under)) / (before + after)
        slope = lambda v, size: math.copysign(n * abs(v / size) ** (n - 1) / size, v)
        return g.unit((along, slope(y, section[0]), slope(z - section[1], height)))

    corners = []
    for face in mesh["faces"][:faces]:
        points = [mesh["vertices"][i] for i in face]
        fs, _, wl = (sum(p[k] for p in points) / len(points) for k in range(3))
        under = wl <= curves["section"](fs)[2]
        corners.append([normal(p, 1 if p[0] < fs else -1, under) for p in points])
    return {**mesh, "corner_normals": corners + [None] * (len(mesh["faces"]) - len(corners))}


def fuselage_material(airframe, band, fs):
    stripe = airframe["fuselage"]["stripe"]
    if stripe["fs"][0] <= fs <= stripe["fs"][1]:
        return {ACCENT: "paint_accent", TRIM: "paint_trim"}.get(band, "paint_white")
    return "paint_white"


def cabin_trim_range(airframe):
    """The stations between which the cabin has trim inside: the foot of the windshield to the aft door post."""
    sill = airframe["fuselage"]["glazing"]["sill"]
    return sill[0][0], sill[-1][0]


# From the foot of the windshield to the panel, inches.
DASH_DEPTH = 6.7


def fuselage_rings(airframe):
    """The stations and rings of the faceted skin, shared by the exterior, the panes, the lining and the dash."""
    profile, glazing, stripe = (airframe["fuselage"][k] for k in ("profile", "glazing", "stripe"))
    curves = fuselage_curves(airframe)
    # The outline is hollow and turns sharply at the foot of the windshield.
    foot = cabin_trim_range(airframe)[0]
    marks = sorted({s[0] for s in profile["sections"]} | set(cabin_trim_range(airframe)) | set(stripe["fs"])
                   | set(g.subdivide([foot, foot + DASH_DEPTH], 1.0)))
    stations = g.subdivide(marks, 3.0)

    def ring(fs):
        heights = [g.polyline(line, fs) for line in stripe["lines"]] + [g.polyline(glazing["sill"], fs)]
        at = fuselage_section(curves, fs)
        return g.banded_ring(fs, at, lambda wl: fuselage_theta(curves, fs, wl), heights, BANDS)

    return stations, [ring(fs) for fs in stations]


def on_skin(curves, stations, fs, theta, proud=PROUD):
    """A point on the starboard skin, moved outwards by `proud`, or inwards if that is negative.

    The skin is flat from one of its stations to the next, so that face lies
    outside or inside the smooth curve: take the one that is farther to that side.
    """
    def at(station):
        section = fuselage_section(curves, station)
        (y0, z0), (y1, z1) = section(max(theta - 0.5, -90.0)), section(min(theta + 0.5, 90.0))
        along = math.hypot(y1 - y0, z1 - z0) or 1.0
        y, z = section(theta)
        return (station, y + proud * (z1 - z0) / along, z - proud * (y1 - y0) / along)

    k = min(max(bisect.bisect_right(stations, fs), 1), len(stations) - 1)
    a, b = stations[k - 1], stations[k]
    middle = curves["section"](fs)[1]
    farther = max if proud > 0.0 else min
    return farther(at(fs), g.lerp3(at(a), at(b), (fs - a) / (b - a)), key=lambda p: math.hypot(p[1], p[2] - middle))


def outer_triangles(vertices, face):
    """A face of four corners as two triangles, along the diagonal that lies farther from the centreline."""
    a, b, c, d = face
    out = lambda p, q: math.hypot(*(vertices[p][i] + vertices[q][i] for i in (1, 2)))
    return ((a, b, c), (a, c, d)) if out(a, c) >= out(b, d) else ((a, b, d), (b, c, d))


def evenly(points, count):
    """`count + 1` points at equal distances along a polyline of 3D points."""
    lengths = [0.0]
    for a, b in zip(points, points[1:]):
        lengths.append(lengths[-1] + g.norm(g.sub(b, a)))
    out, k = [], 0
    for i in range(count + 1):
        at = lengths[-1] * i / count
        while k < len(points) - 2 and lengths[k + 1] < at:
            k += 1
        step = lengths[k + 1] - lengths[k]
        out.append(g.lerp3(points[k], points[k + 1], (at - lengths[k]) / step if step > 0 else 0.0))
    return out


def window(curves, stations, outline, count):
    """A pane on the starboard skin between the `lower` and `upper` edge of an outline, or up to the crown.

    It has a row at each station of the skin, so that no face of the skin
    comes through it. It has more rows where an edge is steep. A pane that reaches the crown is completed by its
    mirror image.
    """
    lower, upper = outline["lower"], outline.get("upper")
    corners = {
        g.lerp(a[0], b[0], k / n)
        for edge in (lower, upper or []) for a, b in zip(edge, edge[1:])
        for n in (max(1, math.ceil(math.dist(a, b) / 2.0)),) for k in range(n + 1)
    }
    marks = sorted(corners | {fs for fs in stations if min(corners) < fs < max(corners)})
    rows = []
    for fs in g.subdivide(marks, 2.0):
        lo = fuselage_theta(curves, fs, g.polyline(lower, fs))
        hi = fuselage_theta(curves, fs, g.polyline(upper, fs)) if upper else 90.0
        rows.append(evenly([on_skin(curves, stations, fs, g.lerp(lo, hi, k / 60)) for k in range(61)], count))
    if not upper:
        rows = [row[:-1] + [(row[-1][0], 0.0, row[-1][2])] for row in rows]
    return g.loft(rows, cap_start=False, cap_end=False, closed=False)


def seam(curves, stations, path, width):
    """A dark line of `width` along a path of (FS, WL) on the starboard skin."""
    flat = [(fs, 0.0, wl) for fs, wl in path]
    length = sum(g.norm(g.sub(b, a)) for a, b in zip(flat, flat[1:]))
    line = evenly(flat, max(2, math.ceil(length / 2.0)))
    rows = []
    for i, p in enumerate(line):
        a, b = line[max(i - 1, 0)], line[min(i + 1, len(line) - 1)]
        across = g.scale(g.unit(g.cross(g.sub(b, a), RIGHT)), width / 2)
        rows.append([on_skin(curves, stations, q[0], fuselage_theta(curves, q[0], q[2])) for q in (g.sub(p, across), g.add(p, across))])
    return g.loft(rows, cap_start=False, cap_end=False, closed=False)


def nose_station(curves, bl, wl):
    """The station at which the front of the cowl passes through a butt line and waterline."""
    def inside(fs):
        section = curves["section"](fs)
        height, n = quarter(section, wl)
        return abs(bl / section[0]) ** n + abs((wl - section[1]) / height) ** n <= 1.0
    lo, hi = -36.2, 0.0
    for _ in range(40):
        mid = (lo + hi) / 2
        lo, hi = (lo, mid) if inside(mid) else (mid, hi)
    return hi


def inlets(airframe, curves):
    """The cooling air inlets as dark patches on the front of the cowl, and the scoop below it."""
    spec = airframe["fuselage"]["inlets"]
    lower, upper = spec["cooling"]["lower"], spec["cooling"]["upper"]
    rows = []
    for bl in g.subdivide(sorted({p[0] for p in lower + upper}), 0.8):
        heights = [g.lerp(g.polyline(lower, bl), g.polyline(upper, bl), k / 6) for k in range(7)]
        rows.append([(nose_station(curves, bl, wl) - 0.35, bl, wl) for wl in heights])
    cooling = g.loft(rows, cap_start=False, cap_end=False, closed=False)
    half, line = spec["scoop_half_width"], spec["scoop"]

    def ring(fs, wl):
        roof = curves["bottom"](fs) + 1.5
        corner = min(1.0, 0.4 * (roof - wl))
        return [(fs, half, roof), (fs, half, wl + corner), (fs, half - corner, wl),
                (fs, corner - half, wl), (fs, -half, wl + corner), (fs, -half, roof)]

    rings = [ring(*p) for p in line]
    mouth = [(p[0] - 0.05, p[1] * 0.86, p[2] * 0.86 + rings[1][0][2] * 0.14 - 0.3) for p in rings[1]]
    return [
        piece("inlet_black", cooling), piece("inlet_black", g.mirrored(cooling)),
        piece("paint_white", g.loft(rings[1:])),
        piece("inlet_black", {"vertices": mouth, "faces": [tuple(reversed(range(len(mouth))))]}),
    ]


def fuselage(airframe):
    glazing, seams = airframe["fuselage"]["glazing"], airframe["fuselage"]["seams"]
    curves = fuselage_curves(airframe)
    stations, rings = fuselage_rings(airframe)
    mesh = g.loft(rings)
    around = 2 * sum(BANDS)
    skin = [outer_triangles(mesh["vertices"], face) for face in mesh["faces"][:-2]]
    paint = [
        fuselage_material(airframe, g.band_of_face(i, BANDS)[0], (a + b) / 2)
        for a, b in zip(stations, stations[1:])
        for i in range(around)
    ]
    exterior = with_skin_normals(curves, {
        "vertices": mesh["vertices"],
        "faces": [t for pair in skin for t in pair] + mesh["faces"][-2:],
        "face_materials": [m for m in paint for _ in range(2)] + ["paint_white", "paint_white"],
    }, len(mesh["faces"]) * 2 - 4)
    both = lambda material, m: [piece(material, m), piece(material, g.mirrored(m))]
    panes = [window(curves, stations, glazing[name], count) for name, count in
             (("windshield", 14), ("rear_window", 10), ("door_window", 5), ("rear_side_window", 5))]
    glass = [piece("glass", with_skin_normals(curves, m, len(m["faces"]))) for pane in panes for m in (pane, g.mirrored(pane))]
    lines = [seam(curves, stations, seams[name], seams["width"]) for name in ("cabin_door", "cowl")]
    return [exterior] + [piece("panel_charcoal", m) for m in cabin_lining(airframe, curves, stations, rings)] \
        + glass \
        + [p for m in lines for p in both("seam_grey", m)] \
        + [piece("seam_grey", g.mirrored(seam(curves, stations, seams["baggage_door"], seams["width"])))] \
        + inlets(airframe, curves)


# The lining of the cabin: how far its two sides are inside the skin, how far
# it comes over the edges of a window, over its rear end, which the pilot sees
# at a flat angle, and over its front end, and its last station, inches.
LINING = (0.15, 0.45)
LIP = 0.7
END_LIP = 1.5
SMALL_LIP = 0.45
CABIN_END = 113.0
OVERLAP = 0.2


def cabin_lining(airframe, curves, stations, rings):
    """The inside of the cabin with an opening at each window: closed shells, since only the front of a face is drawn."""
    glazing = airframe["fuselage"]["glazing"]
    panes = [glazing[name] for name in ("windshield", "door_window", "rear_side_window", "rear_window")]
    # The windshield has a small lip at its rear end too, where a large one widens the door post.
    def span(pane):
        lip = SMALL_LIP if pane is panes[0] else END_LIP
        return pane["lower"][0][0] + SMALL_LIP, pane["lower"][-1][0] - lip

    first = cabin_trim_range(airframe)[0]
    ends = sorted({first, CABIN_END} | {fs for pane in panes for fs in span(pane)})
    corners = {p[0] for pane in panes for edge in ("lower", "upper") for p in pane.get(edge, [])}
    theta = lambda fs, wl: fuselage_theta(curves, fs, wl)

    def opening(pane, fs):
        if pane is panes[0]:
            return theta(fs, g.polyline(pane["lower"], fs) + g.lerp(SMALL_LIP, LIP, g.smooth_step(7.0, 14.0, fs))), 90.0
        near = (fs - SMALL_LIP, fs, fs + END_LIP)
        lower = max(g.polyline(pane["lower"], x) for x in near) + LIP
        if "upper" not in pane:
            return theta(fs, lower), 90.0
        upper = min(g.polyline(pane["upper"], x) for x in near) - LIP
        return theta(fs, min(lower, (lower + upper) / 2)), theta(fs, max(upper, (lower + upper) / 2))

    half = sum(BANDS) + 1

    def inside(fs, theta, inset):
        """A point inside the smooth skin and inside its flat faces, which cut the corners of the section."""
        x, y, z = on_skin(curves, stations, fs, theta, -inset)
        k = min(max(bisect.bisect_right(stations, fs), 1), len(stations) - 1)
        share = (fs - stations[k - 1]) / (stations[k] - stations[k - 1])
        flat = [g.lerp3(a, b, share) for a, b in zip(rings[k - 1][:half], rings[k][:half])]
        width = g.polyline([(p[2], p[1]) for p in flat], z)
        return x, 0.0 if abs(theta) == 90.0 else max(0.0, min(y, width - inset)), z

    def strip(fs, lo, hi, count):
        """A section of the shell between two angles: up the outer side and down the inner one."""
        def side(inset):
            return evenly([inside(fs, g.lerp(lo, hi, k / 60), inset) for k in range(61)], count)
        return side(LINING[0]) + side(LINING[1])[::-1]

    shells = []
    for a, b in zip(ends, ends[1:]):
        open_here = [pane for pane in panes if span(pane)[0] <= a and b <= span(pane)[1]]
        # The points of two shells are not at the same places, so the shells overlap.
        a, b = max(a - OVERLAP, first), min(b + OVERLAP, CABIN_END)
        rows = [a] + sorted(fs for fs in corners | set(stations) if a + 0.05 < fs < b - 0.05) + [b]
        # From below: each opening starts higher than the one before it.
        edges = {fs: [-90.0] + [t for pane in open_here for t in opening(pane, fs)] + [90.0] for fs in rows}
        for k in range(len(open_here) + 1):
            if k and "upper" not in open_here[k - 1]:
                continue  # The pane goes over the top.
            shells.append(g.loft([strip(fs, edges[fs][2 * k], edges[fs][2 * k + 1], 5 if k else 12) for fs in rows]))
    outline = evenly([inside(CABIN_END, -90.0 + 3.0 * k, LINING[0]) for k in range(61)], 24)
    wall = lambda fs: [(fs, y, z) for _, y, z in outline]
    shells.append(g.loft([wall(CABIN_END - 0.6), wall(CABIN_END)]))
    return [m for shell in shells for m in (shell, g.mirrored(shell))]


def dashboard(airframe):
    """Opaque glare shield from the windshield base to the pilot-facing panel.

    Follow the cabin skin down to the keel to close the aft view into the
    cowling. The small inset keeps the outside livery clear of the insert.
    """
    front = cabin_trim_range(airframe)[0]
    aft = front + DASH_DEPTH
    stations, rings = fuselage_rings(airframe)
    vertices, faces = [], []
    for fs, ring in zip(stations, rings):
        if not front <= fs <= aft:
            continue
        # Fit to the actual faces that the GPU draws. An independently
        # tessellated smooth ellipse can lie outside the chords of the skin.
        mid = (max(p[2] for p in ring) + min(p[2] for p in ring)) / 2
        inset = [(fs, y * .98, mid + (z - mid) * .98) for _, y, z in ring]
        crown = min(g.lerp(16.9, 17.9, (fs-front)/(aft-front)), max(p[2] for p in inset) - .02)
        section = []
        for a, b in zip(inset, inset[1:] + inset[:1]):
            if a[2] <= crown:
                section.append(a)
            if (a[2] < crown < b[2]) or (b[2] < crown < a[2]):
                _, y, _ = g.lerp3(a, b, (crown-a[2])/(b[2]-a[2]))
                section.append((fs, y, crown))
        lip = [p for p in section if p[2] == crown]
        n = len(vertices)
        vertices.extend([max(lip), min(lip)])
        if n:
            faces.append((n-2, n-1, n+1, n))
        if fs == aft:
            # The panel is seen from aft. Its perimeter meets the glare
            # shield, but no duplicate lower skin is needed around the bay.
            start = len(vertices)
            vertices.extend(section)
            faces.append(tuple(range(start, len(vertices))))
    return piece("panel_charcoal", {"vertices": vertices, "faces": faces})


def blister(airframe, centre, size, rake=0.0):
    """A flat streamlined fairing on the starboard fuselage skin, round something that comes out of it.

    `centre` is (FS, WL), `size` its length, height and how far it stands
    off the skin, `rake` how much it climbs per inch aft.
    """
    curves = fuselage_curves(airframe)
    stations, _ = fuselage_rings(airframe)
    length, height, off = size
    rows = []
    for u in (-0.985, -0.9, -0.7, -0.4, -0.1, 0.2, 0.5, 0.75, 0.93, 0.99):
        fs, half = centre[0] + u * length / 2, math.sqrt(1.0 - abs(u) ** 2.2)
        row = []
        for v in (-1.0, -0.92, -0.7, -0.35, 0.0, 0.35, 0.7, 0.92, 1.0):
            wl = centre[1] + rake * (fs - centre[0]) + v * half * height / 2
            fs_, y, z = on_skin(curves, stations, fs, fuselage_theta(curves, fs, wl))
            row.append((fs_, y - 0.4 + (off + 0.4) * half * math.sqrt(1.0 - v * v), z))
        rows.append(row)
    return g.loft(rows, closed=True)


# --- wing ----------------------------------------------------------------

def wing_station(airframe, ws):
    """The wing section at wing station `ws` on the right-hand wing."""
    wing = airframe["wing"]
    plan, pos, sec = wing["planform"], wing["position"], wing["section"]
    outboard = max(0.0, (ws - wing["break_ws"]) / (wing["tip_ws"] - wing["break_ws"]))
    chord = g.lerp(plan["root_chord"], plan["tip_chord"], outboard)
    section = g.naca4(0.02, 0.4, 0.12)
    twist = lambda at: math.radians(g.polyline(list(zip(sec["twist_ws"], (sec["root_incidence"], sec["tip_incidence"]))), at))

    def spar(incidence, chord):
        """How far the lower surface at the front spar is above the leading edge."""
        x = sec["front_spar"]
        return chord * (section[1](x) * math.cos(incidence) - x * math.sin(incidence))

    incidence = twist(ws)
    # Dihedral is that of the lower surface at the front spar. It starts at
    # the root rib; the centre section is flat.
    lift = max(0.0, ws - wing["root_ws"]) * tan(sec["dihedral"]) + spar(twist(0.0), plan["root_chord"]) - spar(incidence, chord)
    return {
        "le": (pos["root_leading_edge_fs"] + plan["tip_leading_edge_aft"] * outboard, ws, pos["root_leading_edge_wl"] + lift),
        "chord": chord,
        "chord_dir": (math.cos(incidence), 0.0, -math.sin(incidence)),
        "up": (math.sin(incidence), 0.0, math.cos(incidence)),
        "section": section,
    }


def aileron_hinge_fraction(airframe, ws):
    a = airframe["aileron"]
    t = (ws - a["inboard_ws"]) / (a["outboard_ws"] - a["inboard_ws"])
    return 1.0 - g.lerp(a["inboard_chord"], a["outboard_chord"], t) / wing_station(airframe, ws)["chord"]


def chord_point(station, x, lift=0.0):
    """The point at chord fraction `x` on a station's chord line, `lift` units above it."""
    return g.add(station["le"], g.add(g.scale(station["chord_dir"], x * station["chord"]), g.scale(station["up"], lift)))


def corner_setback(distance_from_tip, across, along):
    """How far a rounded tip corner pulls an edge back, a quarter ellipse `across` by `along`."""
    inside = min(1.0, max(0.0, 1.0 - distance_from_tip / across))
    return along * (1.0 - math.sqrt(1.0 - inside ** 2))


def wing_tip(airframe):
    """The tip fairing: the upper surface curves down to the lower one at the tip, and the front corner is rounded."""
    wing = airframe["wing"]
    span = wing["planform"]["tip_fairing_span"]
    across, along = wing["planform"]["tip_corner"]
    upper, lower = wing_station(airframe, wing["tip_ws"])["section"]

    def drooped(d):
        st = wing_station(airframe, wing["tip_ws"] + d)
        depth = max(0.03, math.sqrt(max(0.0, 1.0 - (d / span) ** 2)))
        back = corner_setback(span - d, across, along)
        return {**st, "le": g.add(st["le"], g.scale(st["chord_dir"], back)), "chord": st["chord"] - back,
                "section": (lambda x: lower(x) + depth * (upper(x) - lower(x)), lower)}

    return g.surface([drooped(span * f) for f in (0.0, 0.2, 0.4, 0.6, 0.75, 0.87, 0.95, 0.985, 1.0)], chordwise=16)


def flap_ring(st, skin_x, flap_x):
    """A slotted flap's section: the wing's behind `skin_x`, a round nose tucked under the skin ahead of it."""
    upper, lower = st["section"]
    gap = 0.35 / st["chord"]
    nose = (upper(flap_x) + lower(flap_x)) / 2 - 0.004
    ahead = skin_x - flap_x
    top = [(1.0, upper(1.0)), (0.93, upper(0.93)), (0.87, upper(0.87)), (skin_x, upper(skin_x) - gap)]
    top += [(skin_x - ahead * f, g.lerp(nose, upper(skin_x) - gap, math.sqrt(1.0 - f ** 2))) for f in (0.4, 0.75, 0.95)]
    under = [(flap_x + ahead * f, g.lerp(nose, lower(flap_x + ahead * 0.35), math.sqrt(1.0 - (1.0 - f / 0.35) ** 2))) for f in (0.0, 0.08, 0.2)]
    under += [(x, lower(x)) for x in (flap_x + ahead * 0.35, skin_x, 0.87, 0.93)]
    return [chord_point(st, x, z * st["chord"]) for x, z in top + under]


def strobe_position(airframe):
    """The butt line of the right wing's tip, and the middle of the light on it."""
    wing = airframe["wing"]
    tip_y = wing["tip_ws"] + wing["planform"]["tip_fairing_span"]
    st = wing_station(airframe, tip_y)
    x = wing["strobe"]["chord_fraction"]
    return tip_y, chord_point(st, x, st["section"][1](x) * st["chord"] + 0.4)


def wing_parts(airframe, side):
    """Fixed wing, flap and aileron of one side (`side` is +1 right, -1 left)."""
    wing, flap, aileron = airframe["wing"], airframe["flap"], airframe["aileron"]
    name = "right" if side > 0 else "left"
    station = lambda ws: wing_station(airframe, ws)
    flap_x = 1.0 - flap["chord_fraction"]
    skin_x = 1.0 - flap["visible_chord"] / wing["planform"]["root_chord"]
    upper = station(0.0)["section"][0]
    flap_span = g.subdivide([flap["inboard_ws"], flap["outboard_ws"]], 40.0)
    aileron_span = g.subdivide([aileron["inboard_ws"], aileron["outboard_ws"]], 36.0)
    with_x = lambda ws, **kw: {**station(ws), **kw}

    tip_y, tip_centre = strobe_position(airframe)
    strobe = g.revolve(
        [(-1.5, 0.0), (-1.0, 0.7), (0.0, 0.9), (wing["strobe"]["protrusion"], 0.0)], tip_centre, RIGHT, 10,
    )
    strut = airframe["wing"]["strut"]
    foot_fs, foot_wl = strut["lower"]
    strut_foot = (foot_fs, fuselage_half_width(airframe, foot_fs, foot_wl), foot_wl)
    strut_dir = g.unit(g.sub(strut["upper"], strut_foot))
    strut_across = g.unit(g.cross(strut_dir, AFT))
    strut_section = g.ellipse(AFT, strut_across, strut["chord"] / 2, strut["thickness"] / 2, 14)
    # The strut ends inside the wing: carry its line up to the chord plane there.
    over = station(strut["upper"][1])
    strut_top = g.add(strut["upper"], g.scale(strut_dir, (chord_point(over, 0.3)[2] - strut["upper"][2]) / strut_dir[2]))

    fixed = [
        # The centre section: the wing runs through the cabin roof to the centreline,
        # where it meets the other side.
        piece("paint_white", g.surface([station(0.0), station(flap["inboard_ws"])], chordwise=16)),
        piece("paint_white", g.surface([station(ws) for ws in flap_span], x1=flap_x, chordwise=14)),
        # The upper skin carries on over the flap's nose.
        piece("paint_white", g.surface(
            [{**station(ws), "section": (upper, lambda x: upper(x) - 0.25 / wing["planform"]["root_chord"])} for ws in flap_span],
            x0=flap_x - 0.005, x1=skin_x, chordwise=3)),
        piece("paint_white", g.surface(
            [with_x(ws, x1=aileron_hinge_fraction(airframe, ws)) for ws in aileron_span], chordwise=14)),
        piece("paint_white", g.surface([station(aileron["outboard_ws"]), station(wing["tip_ws"])], chordwise=16)),
        piece("paint_accent", wing_tip(airframe)),
        piece("strobe_clear", strobe),
        piece("paint_white", g.tube(
            [g.sub(strut_foot, g.scale(strut_dir, 2.0)), strut_top],
            lambda i: strut_section)),
        piece("paint_white", blister(airframe, strut["lower"], strut["foot_fairing"])),
    ]
    flap_pieces = [piece("paint_white", g.loft([flap_ring(station(ws), skin_x, flap_x) for ws in flap_span]))]
    aileron_pieces = [piece("paint_white", g.surface(
        [with_x(ws, x0=aileron_hinge_fraction(airframe, ws)) for ws in aileron_span], chordwise=6))]

    # Hinge lines, inboard end to outboard end on the right-hand wing.
    below = -flap["pivot_below_nose"]
    flap_line = [chord_point(station(ws), flap_x, below) for ws in (flap_span[0], flap_span[-1])]
    aileron_line = [chord_point(station(ws), aileron_hinge_fraction(airframe, ws)) for ws in (aileron_span[0], aileron_span[-1])]

    def hinge(line):
        """Pivot at mid span and the axis about which positive rotation lowers the trailing edge."""
        a, b = (line if side > 0 else [mirror_point(p) for p in reversed(line)])
        return g.lerp3(a, b, 0.5), g.unit(g.sub(b, a))

    flip = (lambda pieces: pieces) if side > 0 else mirror_pieces
    flap_pivot, flap_axis = hinge(flap_line)
    aileron_pivot, aileron_axis = hinge(aileron_line)
    root = station(wing["root_ws"])["le"]
    return [
        part("wing_" + name, (root[0], side * root[1], root[2]), flip(fixed)),
        part("flap_" + name, flap_pivot, flip(flap_pieces), parent="wing_" + name,
             articulation=articulation(airframe, "flap_" + name, flap_axis)),
        part("aileron_" + name, aileron_pivot, flip(aileron_pieces), parent="wing_" + name,
             articulation=articulation(airframe, "aileron_" + name, aileron_axis)),
    ]


# --- horizontal tail -----------------------------------------------------

def tail_station(airframe, bl):
    """The horizontal tail section at butt line `bl`, stabilizer and elevator as one aerofoil.

    The leading and trailing edges are straight from the centreline to the
    tip. `hinge` is the chord fraction of the hinge line.
    """
    stab, elev = airframe["stabilizer"], airframe["elevator"]
    t = bl / stab["half_span"]
    ahead = g.lerp(stab["root_chord_ahead_of_hinge"], stab["tip_chord_ahead_of_hinge"], t)
    chord = ahead + g.lerp(elev["root_chord"], elev["tip_chord"], t)
    incidence = math.radians(stab["incidence"])
    chord_dir = (math.cos(incidence), 0.0, -math.sin(incidence))
    return {
        "le": g.sub((stab["hinge_fs"], bl, stab["wl"]), g.scale(chord_dir, ahead)),
        "chord": chord,
        "chord_dir": chord_dir,
        "up": (math.sin(incidence), 0.0, math.cos(incidence)),
        "section": g.naca4(0.0, 0.4, stab["thickness_ratio"]),
        "hinge": ahead / chord,
    }


def stabilizer_tip_station(airframe, bl):
    """The stabilizer outboard of the horn: the part of the tail section ahead of the horn.

    Towards the tip the leading edge corner is rounded; the section keeps
    its trailing edge and shrinks towards it.
    """
    stab, elev = airframe["stabilizer"], airframe["elevator"]
    st = tail_station(airframe, bl)
    back = corner_setback(stab["half_span"] - bl, *stab["tip_corner"])
    chord = st["chord"] - back
    ahead = st["hinge"] * st["chord"] - back
    return {**st, "le": g.add(st["le"], g.scale(st["chord_dir"], back)), "chord": chord,
            "x1": (ahead - elev["horn_chord"] - elev["horn_gap"]) / chord}


def horn_station(airframe, bl):
    """The elevator outboard of `horn_bl`: an aerofoil of its own from the horn's nose to the trailing edge.

    It is as thick at the hinge as the tail section inboard of it, so the
    elevator's surface carries on across the step in its leading edge.
    """
    stab, elev = airframe["stabilizer"], airframe["elevator"]
    st = tail_station(airframe, bl)
    behind = st["chord"] * (1.0 - st["hinge"]) - corner_setback(stab["half_span"] - bl, elev["tip_corner"], elev["tip_corner"])
    chord = elev["horn_chord"] + behind
    half_thickness_at_hinge = st["section"][0](st["hinge"]) * st["chord"]
    unit_section = g.naca4(0.0, 0.4, 1.0)[0](elev["horn_chord"] / chord) * chord
    return {**st, "le": g.sub((stab["hinge_fs"], bl, stab["wl"]), g.scale(st["chord_dir"], elev["horn_chord"])), "chord": chord,
            "section": g.naca4(0.0, 0.4, half_thickness_at_hinge / unit_section)}


def tail_parts(airframe):
    stab, elev, tab = airframe["stabilizer"], airframe["elevator"], airframe["elevator_tab"]
    station = lambda bl: tail_station(airframe, bl)
    fixed_x = lambda bl: {**station(bl), "x1": station(bl)["hinge"]}
    tab_x = lambda bl: 1.0 - tab["chord"] / station(bl)["chord"]
    half_span, horn_bl = stab["half_span"], elev["horn_bl"]

    def elevator_strip(bl0, bl1, cut_for_tab=False):
        def st(bl):
            s = station(bl)
            return {**s, "x0": s["hinge"], "x1": tab_x(bl) if cut_for_tab else 1.0}
        return g.surface([st(bl0), st(bl1)], chordwise=5)

    # The slanted inboard end: from almost nothing at the hinge to the full chord.
    root = station(elev["root_bl"])
    root_end = g.surface([
        {**root, "x0": root["hinge"], "x1": root["hinge"] + 0.02},
        {**station(elev["root_trailing_bl"]), "x0": station(elev["root_trailing_bl"])["hinge"]},
    ], chordwise=5)

    tip_levels = [horn_bl] + [half_span - stab["tip_corner"][0] * f for f in (1.0, 0.7, 0.4, 0.2, 0.08, 0.0)]
    stabilizer_tip = g.surface([stabilizer_tip_station(airframe, bl) for bl in tip_levels], chordwise=8)
    horn_levels = [horn_bl] + [half_span - elev["tip_corner"] * f for f in (1.0, 0.6, 0.3, 0.1, 0.0)]
    horn_mesh = g.surface([horn_station(airframe, bl) for bl in horn_levels], chordwise=8)

    stabilizer_right = [
        piece("paint_white", g.surface([fixed_x(0.0), fixed_x(horn_bl)], chordwise=12)),
        piece("paint_white", stabilizer_tip),
    ]
    inboard = elev["root_trailing_bl"]
    plain_half = [
        piece("paint_white", root_end),
        piece("paint_white", elevator_strip(inboard, horn_bl)),
        piece("paint_white", horn_mesh),
    ]
    tab_half = [
        piece("paint_white", root_end),
        piece("paint_white", elevator_strip(inboard, tab["inboard_bl"])),
        piece("paint_white", elevator_strip(tab["inboard_bl"], tab["outboard_bl"], cut_for_tab=True)),
        piece("paint_white", elevator_strip(tab["outboard_bl"], horn_bl)),
        piece("paint_white", horn_mesh),
    ]
    tab_stations = [{**station(bl), "x0": tab_x(bl)} for bl in (tab["inboard_bl"], tab["outboard_bl"])]
    tab_mid = (tab["inboard_bl"] + tab["outboard_bl"]) / 2
    return [
        part("stabilizer", (stab["hinge_fs"] - stab["root_chord_ahead_of_hinge"], 0.0, stab["wl"]),
             stabilizer_right + mirror_pieces(stabilizer_right)),
        part("elevator", (stab["hinge_fs"], 0.0, stab["wl"]), tab_half + mirror_pieces(plain_half),
             parent="stabilizer", articulation=articulation(airframe, "elevator", RIGHT)),
        part("elevator_tab", chord_point(station(tab_mid), tab_x(tab_mid)),
             [piece("paint_white", g.surface(tab_stations, chordwise=3))],
             parent="elevator", articulation=articulation(airframe, "elevator_tab", RIGHT)),
    ]


# --- vertical tail -------------------------------------------------------

def rudder_hinge_fs(airframe, wl):
    r = airframe["rudder"]
    return r["hinge_point"][0] + (wl - r["hinge_point"][1]) * tan(r["hinge_sweep"])


def fin_station(airframe, wl):
    """The vertical tail section at waterline `wl`, fin and rudder as one aerofoil.

    `hinge` is the chord fraction where the rudder starts: the hinge line,
    the horn's nose above `horn_wl`, or the end of the tailcone.
    """
    fin, r = airframe["fin"], airframe["rudder"]
    (fs0, wl0), (fs1, wl1) = fin["root_leading_edge"], fin["tip_leading_edge"]
    le = fs0 + (wl - wl0) * (fs1 - fs0) / (wl1 - wl0) if wl < wl1 else g.polyline([(z, x) for x, z in fin["cap"]], wl)
    edge = sorted((z, x) for x, z in r["trailing_edge"])
    te = g.polyline(edge, wl)
    front = r["horn_fs"] if wl > r["horn_wl"] else max(rudder_hinge_fs(airframe, wl), r["foot_fs"])
    chord = te - le
    return {
        "le": (le, 0.0, wl),
        "chord": chord,
        "chord_dir": AFT,
        "up": RIGHT,
        "section": g.naca4(0.0, 0.4, fin["thickness_ratio"] * min(1.0, 42.0 / chord)),
        "hinge": (front - le) / chord,
    }


def fin_parts(airframe):
    fin, r = airframe["fin"], airframe["rudder"]
    station = lambda wl: fin_station(airframe, wl)
    base = airframe["fuselage"]["profile"]["sections"][-1][1] - 1.5
    horn = r["horn_wl"] - 0.1
    until = lambda st, fs: {**st, "x1": (fs - st["le"][0]) / st["chord"]}
    ahead_of_hinge = lambda wl: until(station(wl), rudder_hinge_fs(airframe, wl) - 0.15)
    ahead_of_horn = lambda wl: until(station(wl), r["horn_fs"] - 0.4)
    fixed = [
        piece("paint_white", g.surface([ahead_of_hinge(wl) for wl in g.subdivide([base, horn], 14.0)], chordwise=12)),
        piece("paint_white", g.surface([ahead_of_horn(wl) for wl in [horn] + [wl for _, wl in fin["cap"]] if wl >= horn], chordwise=12)),
    ]

    # The dorsal fin: a thin section from the tailcone's top up to the fin's leading edge.
    edge = [(wl, fs) for fs, wl in fin["dorsal"]]

    def dorsal_station(wl):
        le, end = g.polyline(edge, wl), station(wl)["le"][0] + 8.0
        return {**station(wl), "le": (le, 0.0, wl), "chord": end - le,
                "section": g.naca4(0.0, 0.4, fin["dorsal_thickness"] / (end - le))}

    levels = g.subdivide(sorted({19.0} | {wl for _, wl in fin["dorsal"]}), 2.0)
    beacon = g.revolve([(-0.5, 1.6), (0.0, 1.6), (2.4, 1.5), (fin["beacon_top_wl"] - r["top_wl"], 0.0)],
                       (fin["beacon_fs"], 0.0, r["top_wl"]), UP, 10, cap_start=False)

    light_fs, light_wl = r["tail_light"]
    end = station(light_wl)
    tail_light = g.revolve([(-2.5, 0.75), (0.0, 0.75), (light_fs - end["le"][0] - end["chord"], 0.0)],
                           (end["le"][0] + end["chord"], 0.0, light_wl), AFT, 8)
    behind = lambda wl: {**station(wl), "x0": station(wl)["hinge"]}
    foot, (knee_fs, knee_wl) = r["trailing_edge"][0], r["trailing_edge"][1]
    low = [foot[1] + (knee_wl - foot[1]) * f for f in (0.0, 0.35, 0.7, 1.0)]
    rudder_levels = low + g.subdivide([knee_wl, r["trailing_edge"][2][1], r["horn_wl"]], 12.0)[1:]
    hinge_axis = g.unit((-math.sin(math.radians(r["hinge_sweep"])), 0.0, -math.cos(math.radians(r["hinge_sweep"]))))
    return [
        part("fin", (fin["root_leading_edge"][0], 0.0, fin["root_leading_edge"][1]), fixed + [
            piece("paint_white", g.surface([dorsal_station(wl) for wl in levels], chordwise=8)),
            piece("beacon_red", beacon),
        ]),
        part("rudder", (r["hinge_point"][0], 0.0, r["hinge_point"][1]), [
            piece("paint_white", g.surface([behind(wl) for wl in rudder_levels], chordwise=6)),
            piece("paint_white", g.surface([behind(wl) for wl in (r["horn_wl"] + 0.01, 71.0, r["top_wl"])], chordwise=6)),
            piece("strobe_clear", tail_light),
        ], parent="fin", articulation=articulation(airframe, "rudder", hinge_axis)),
    ]


# --- propeller -----------------------------------------------------------

def propeller_part(airframe):
    nose, prop = airframe["fuselage"]["nose"], airframe["propeller"]
    axis_wl = airframe["datum"]["waterline"]["propeller_axis_wl"]
    hub = (nose["propeller_fs"], 0.0, axis_wl)
    radius, length = nose["spinner_diameter"] / 2, nose["spinner_base_fs"] - nose["spinner_tip_fs"]
    base = nose["propeller_fs"] - nose["spinner_base_fs"]
    # Nearly a cone, with a small round tip.
    spinner = g.revolve(
        [(base, radius * 0.95), (base + 0.4, radius)]
        + [(base + length * t, radius * (1.0 - t ** 1.25)) for t in (0.15, 0.3, 0.5, 0.7, 0.85, 0.95, 0.985)]
        + [(base + length, 0.0)],
        hub, FORWARD, 24,
    )

    tip_radius = prop["diameter"] / 2
    pitch = 60.0  # inches of advance per turn: the "60" of the 7660 blade design

    def blade_station(r):
        t = r / tip_radius
        chord = 6.0 * math.sqrt(max(0.02, math.sin(math.pi * min(1.0, (t * 1.02) ** 0.75))))
        beta = math.atan2(pitch, 2 * math.pi * r)
        # The upper blade moves to the right; its leading edge leads and points forward.
        chord_dir = g.add(g.scale(LEFT, math.cos(beta)), g.scale(AFT, math.sin(beta)))
        return {
            "le": g.sub(g.add(hub, (0.0, 0.0, r)), g.scale(chord_dir, 0.35 * chord)),
            "chord": chord,
            "chord_dir": chord_dir,
            "up": g.add(g.scale(FORWARD, math.cos(beta)), g.scale(LEFT, math.sin(beta))),
            "section": g.naca4(0.03, 0.4, g.lerp(0.18, 0.06, t)),
        }

    radii = [radius * 0.6] + [tip_radius * f for f in (0.2, 0.3, 0.42, 0.55, 0.68, 0.8, 0.9, 0.96, 0.99, 1.0)]
    blade = g.surface([blade_station(r) for r in radii], chordwise=6)
    other = g.transformed(blade, lambda v: g.rotate_about(v, hub, FORWARD, math.pi))
    return part("propeller", hub, [piece("aluminium", spinner), piece("propeller_black", blade), piece("propeller_black", other)],
                articulation=articulation(airframe, "propeller", FORWARD))


# --- landing gear --------------------------------------------------------

def wheel(centre, diameter, width):
    """Tyre and hub, turning about the butt line through `centre`."""
    r, w = diameter / 2, width / 2
    rim = r * 0.42
    tyre = g.revolve(
        [(-w * 0.8, rim), (-w, rim * 1.25), (-w * 0.92, r * 0.86), (-w * 0.55, r * 0.98), (0.0, r),
         (w * 0.55, r * 0.98), (w * 0.92, r * 0.86), (w, rim * 1.25), (w * 0.8, rim)],
        centre, RIGHT, 24,
    )
    hub = g.revolve([(-w * 0.86, 0.0), (-w * 0.84, rim), (w * 0.84, rim), (w * 0.86, 0.0)], centre, RIGHT, 16)
    return [piece("rubber", tyre), piece("aluminium", hub)]


def wheel_fairing(axle, sections):
    """A speed fairing around the tyre on `axle`: sections [FS, top, bottom, half width] from the axle."""
    column = lambda i: g.smooth_curve([(s[0], s[i]) for s in sections])
    top, bottom, half = column(1), column(2), column(3)

    def ring(fs):
        outline = (half(fs), (top(fs) + bottom(fs)) / 2, top(fs), bottom(fs), 4.0)
        return [(axle[0] + x, axle[1] + y, axle[2] + z) for x, y, z in
                g.banded_ring(fs, lambda theta: g.superellipse_point(*outline, theta), None, [], [10])]

    return piece("paint_white", g.loft([ring(fs) for fs in g.subdivide([s[0] for s in sections], 3.5)]))


def cylinder(a, b, radius, segments=12):
    return g.revolve([(0.0, radius), (g.norm(g.sub(b, a)), radius)], a, g.sub(b, a), segments)


def gear_parts(airframe):
    gear, sizes, fairings = airframe["gear"], airframe["gear"]["tire_sizes"], airframe["gear"]["fairings"]
    fairing = lambda axle, which: wheel_fairing(axle, fairings[which])
    nose_axle, top = tuple(gear["nose_axle"]), tuple(gear["nose_strut_top"])
    # The strut runs from its top to a point above the tyre, on the line towards the axle.
    fork_top = g.add(nose_axle, (1.0, 0.0, sizes["nose_diameter"] / 2 + 1.4))
    down = g.unit(g.sub(fork_top, top))
    along = lambda t: g.lerp3(top, fork_top, t)
    fork = [
        mesh
        for side in (-1.0, 1.0)
        for mesh in (
            cylinder(g.add(fork_top, (0.0, side * 0.8, 0.0)), g.add(fork_top, (0.0, side * 3.4, -0.6)), 0.7, 8),
            cylinder(g.add(fork_top, (0.0, side * 3.4, -0.6)), g.add(nose_axle, (0.0, side * 3.4, 0.0)), 0.6, 8),
        )
    ]
    nose = [
        part("nose_gear_steering", top, [piece("aluminium", cylinder(along(-0.15), along(0.55), 1.4))],
             articulation=articulation(airframe, "nose_gear_steering", down)),
        part("nose_strut", fork_top,
             [piece("aluminium", cylinder(along(0.35), along(1.02), 0.9))] + [piece("aluminium", m) for m in fork],
             parent="nose_gear_steering", articulation=articulation(airframe, "nose_strut", g.scale(down, -1.0))),
        part("nose_wheel", nose_axle, wheel(nose_axle, sizes["nose_diameter"], sizes["nose_width"]),
             parent="nose_strut", articulation=articulation(airframe, "nose_wheel", LEFT)),
        part("nose_wheel_fairing", nose_axle, [fairing(nose_axle, "nose")], parent="nose_strut"),
    ]

    def main(side):
        name = "right" if side > 0 else "left"
        flip = (lambda p: p) if side > 0 else mirror_point
        axle, root = tuple(gear["main_axle"]), tuple(gear["main_leg_root"])
        leg_end = g.add(axle, (0.0, -sizes["main_width"] / 2 - 0.5, 0.0))
        along = g.unit(g.sub(leg_end, root))
        section = g.ellipse(AFT, g.unit(g.cross(along, AFT)), gear["main_leg_chord"] / 2, gear["main_leg_thickness"] / 2, 12)
        leg = [
            piece("paint_white", g.tube([root, leg_end], lambda i: section)),
            piece("aluminium", cylinder(leg_end, g.add(axle, (0.0, sizes["main_width"] / 2, 0.0)), 0.7, 8)),
        ]
        sided = (lambda pieces: pieces) if side > 0 else mirror_pieces
        return [
            part("main_gear_leg_" + name, flip(root), sided(leg),
                 articulation=articulation(airframe, "main_gear_leg_" + name, AFT if side > 0 else FORWARD)),
            part("main_wheel_" + name, flip(axle), sided(wheel(axle, sizes["main_diameter"], sizes["main_width"])),
                 parent="main_gear_leg_" + name, articulation=articulation(airframe, "main_wheel_" + name, LEFT)),
            part("main_wheel_fairing_" + name, flip(axle), sided([fairing(axle, "main")]),
                 parent="main_gear_leg_" + name),
        ]

    # Where each leg comes out of the skin, a fairing fixed to the fuselage.
    root, axle = gear["main_leg_root"], gear["main_axle"]
    t = (fuselage_half_width(airframe, 63.0, -16.0) - root[1]) / (axle[1] - root[1])
    out = g.lerp3(root, axle, t)
    leg_foot = blister(airframe, (out[0] + 1.0, out[2]), gear["main_leg_foot_fairing"], -0.06)
    return [part("main_gear_foot_fairings", (out[0], 0.0, out[2]),
                 [piece("paint_white", leg_foot), piece("paint_white", g.mirrored(leg_foot))])] \
        + nose + main(1) + main(-1)


# --- the airplane --------------------------------------------------------

def metadata(airframe):
    """What a loader needs besides geometry, in SI and the model file's axes."""
    cg, gear, units = airframe["cg"]["reference"], airframe["gear"], airframe["units"]
    eye = airframe["cabin"]["pilot_eye"]
    metre = units["length_m"]
    to_model = lambda fs, bl, wl: [bl * metre, wl * metre, fs * metre]
    return {
        "name": airframe["name"],
        "icao_type": airframe["icao_type"],
        "units": "metres, radians",
        "axes": "x right, y up, z aft (the nose points along -z)",
        "origin": "manufacturer's datum: front face of the firewall on the centreline, at waterline 0",
        "reference_cg": to_model(cg["fs"], 0.0, cg["wl"]),
        "reference_weight_kg": cg["weight"] * units["weight_kg"],
        "ground_y": (gear["ground_wl"] - gear["ground_fs"] * tan(gear["ground_attitude"])) * metre,
        "pilot_eye": to_model(eye["fs"], eye["bl"], eye["wl"]),
        "ground_pitch": math.radians(gear["ground_attitude"]),
        "controls": airframe["controls"],
        "sources": {key: "{} ({}), {}".format(s["title"], s.get("number", "-"), s.get("revision", "")) for key, s in airframe["sources"].items()},
        "lights": lights(airframe, to_model),
    }


def lights(airframe, to_model):
    """The airplane's own lights, where the model draws them: the wingtip
    assemblies (position light and strobe), the beacon on the fin, the
    white position light at the tail, the landing and taxi lights in the
    left wing's leading edge. Model frame; the fixtures' photometry is
    the `lights` crate's (lights/src/fixture.rs)."""
    tip_y, tip = strobe_position(airframe)
    tip_y += airframe["wing"]["strobe"]["protrusion"]
    fin, rudder = airframe["fin"], airframe["rudder"]
    forward = [0.0, 0.0, -1.0]

    def down(degrees):
        return [0.0, -math.sin(math.radians(degrees)), -math.cos(math.radians(degrees))]

    def leading_edge(ws):
        st = wing_station(airframe, ws)
        return chord_point(st, 0.0)

    tip_source = "poh:1-3: position light and strobe in each wingtip"
    out = []
    for side, bl in (("left", -1.0), ("right", 1.0)):
        at = to_model(tip[0], bl * tip_y, tip[2])
        out.append({"fixture": {"kind": "position", "side": side}, "position": at, "axis": forward, "switch": "exterior", "source": tip_source})
        out.append({"fixture": {"kind": "anticollision", "white": True, "rate": 50.0}, "position": at, "axis": forward, "switch": "exterior",
                    "source": tip_source + "; 50 flashes a minute, within 14 CFR 23.1401's 40 to 100: rule"})
    out.append({"fixture": {"kind": "position", "side": "aft"}, "position": to_model(rudder["tail_light"][0], 0.0, rudder["tail_light"][1]),
                "axis": forward, "switch": "exterior", "source": "threeview:1-4: the light at the top of the rudder's trailing edge"})
    out.append({"fixture": {"kind": "anticollision", "white": False, "rate": 45.0}, "position": to_model(fin["beacon_fs"], 0.0, fin["beacon_top_wl"] - 1.0),
                "axis": forward, "switch": "exterior", "source": "the beacon on the fin, poh:1-3; 45 flashes a minute: rule"})
    # The landing and taxi lights: in the left wing's leading edge, the
    # landing light outboard of the taxi light, aimed a little down. Their
    # places and beams are rules: no figure was read for them.
    for name, ws, degrees, peak, half in (("landing", 112.0, 3.0, 100000.0, 5.0), ("taxi", 100.0, 7.0, 25000.0, 12.0)):
        le = leading_edge(ws)
        out.append({"fixture": {"kind": "beam", "peak": peak, "half": half}, "position": to_model(le[0], -ws, le[2]), "axis": down(degrees),
                    "switch": "landing", "source": "the {} light in the left wing's leading edge: place and beam are rules".format(name)})
    return out


def build(airframe):
    """The whole airplane as a model description."""
    parts = (
        [part("fuselage", (0.0, 0.0, 0.0), [*fuselage(airframe), dashboard(airframe)])]
        + wing_parts(airframe, 1)
        + wing_parts(airframe, -1)
        + tail_parts(airframe)
        + fin_parts(airframe)
        + [propeller_part(airframe)]
        + gear_parts(airframe)
    )
    return {
        "name": "c172sp",
        "unit_scale": airframe["units"]["length_m"],
        "metadata": metadata(airframe),
        "materials": airframe["livery"]["materials"],
        "parts": parts,
    }
