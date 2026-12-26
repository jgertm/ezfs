"""What the light aircraft with a skinned cabin have in common.

The model files of the 172S, the Archer and the SR22 are made of these
pieces: a fuselage from a table of cross-sections with its windows, their
lining and the dashboard, wheels and their speed fairings, a slotted flap
and a propeller. All of it is plain data in the station frame, as in
`description.py`; every dimension comes from the airframe file.

A `cabin` says how one aircraft's cabin is made:

    panes         the windows of [fuselage.glazing] and how many faces each
                  has from edge to edge; the first is the windshield
    lining_end    the station of the wall behind the cabin
    dash_depth    from the foot of the windshield to the instrument panel
    lip           how far the lining comes over the edges of a side window, LIP if
                  it is absent
    glare_shield  the waterline of the glare shield at its front and rear
    apron         if true, the front edge of the glare shield goes up to the skin:
                  for an eye so high that it looks under the skin there
    deck_end      if given, `cabin_top` makes the lining above the sill, for a
                  part that the cockpit view leaves out, and `fuselage` closes
                  the tailcone behind the cabin for that view with a deck: from
                  the sill at `lining_end` up to the crown at this station
    floor         with `deck_end`: the waterline of the floor, above the wing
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
    profile, glazing, shoulder = (airframe["fuselage"].get(k) for k in ("profile", "glazing", "shoulder"))
    fixed = lambda points: tuple(map(tuple, points))
    return curves_of(
        fixed(profile["sections"]), tuple(profile.get("creases", ())), shoulder and shoulder["wl"],
        shoulder and fixed(shoulder["half_width"]), fixed(glazing["sill"]),
    )


@functools.lru_cache(maxsize=None)
def curves_of(sections, creases, shoulder_wl, shoulder, sill):
    """`section(fs)` gives the greatest half width of the skin, its waterline,
    the sill, and three quarter ellipses of more or less squareness as
    (height, exponent): the belly, the wall up to the sill, and what is above.
    Without a `shoulder` the last two are one.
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
    squareness, line = column(5, 0.1), shoulder and g.fair_curve(shoulder, 0.05)
    first, last = (shoulder[0][0], shoulder[-1][0]) if shoulder else (0.0, 0.0)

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

    return {"section": section, "bottom": bottom, "creases": creases, "front": sections[0][0]}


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


def fuselage_rings(airframe, cabin):
    """The stations and rings of the faceted skin, shared by the exterior, the panes, the lining and the dash."""
    profile, glazing, stripe = (airframe["fuselage"][k] for k in ("profile", "glazing", "stripe"))
    curves = fuselage_curves(airframe)
    # The outline is hollow and turns sharply at the foot of the windshield.
    foot = cabin_trim_range(airframe)[0]
    marks = sorted({s[0] for s in profile["sections"]} | set(cabin_trim_range(airframe)) | set(stripe["fs"])
                   | set(g.subdivide([foot, foot + cabin["dash_depth"]], 1.0)))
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


def over_crown(pane, fs):
    """Whether a pane goes over the top at a station: up to the first point of its `upper` edge."""
    return "upper" not in pane or (pane.get("over_crown", False) and fs <= pane["upper"][0][0])


def window(curves, stations, outline, count):
    """A pane on the starboard skin between the `lower` and `upper` edge of an outline, or up to the crown.

    With `over_crown`, it goes up to the crown as far aft as its `upper` edge starts.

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
        hi = 90.0 if over_crown(outline, fs) else fuselage_theta(curves, fs, g.polyline(upper, fs))
        rows.append(evenly([on_skin(curves, stations, fs, g.lerp(lo, hi, k / 60)) for k in range(61)], count))
    rows = [row[:-1] + [(row[-1][0], 0.0, row[-1][2])] if over_crown(outline, row[-1][0]) else row for row in rows]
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
    lo, hi = curves["front"], curves["front"] + 36.2
    for _ in range(40):
        mid = (lo + hi) / 2
        lo, hi = (lo, mid) if inside(mid) else (mid, hi)
    return hi


def cooling_inlets(airframe, curves):
    """The cooling air inlets as dark patches on the front of the cowl."""
    spec = airframe["fuselage"]["inlets"]["cooling"]
    lower, upper = spec["lower"], spec["upper"]
    rows = []
    for bl in g.subdivide(sorted({p[0] for p in lower + upper}), 0.8):
        heights = [g.lerp(g.polyline(lower, bl), g.polyline(upper, bl), k / 6) for k in range(7)]
        front = [(nose_station(curves, bl, wl) - 0.35, bl, wl) for wl in heights]
        # Closed behind, inside the cowl: a piece is a solid (build_model.py).
        rows.append(front + [(fs + 1.5, bl, wl) for fs, bl, wl in (front[-1], front[0])])
    cooling = g.loft(rows)
    return [piece("inlet_black", cooling), piece("inlet_black", g.mirrored(cooling))]


def fuselage(airframe, cabin, seams, starboard_seams=(), port_seams=()):
    """The painted skin, the lining and the windows of the cabin, and the joints that [fuselage.seams] names."""
    glazing, paths = airframe["fuselage"]["glazing"], airframe["fuselage"]["seams"]
    curves = fuselage_curves(airframe)
    stations, rings = fuselage_rings(airframe, cabin)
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
    panes = [window(curves, stations, glazing[name], count) for name, count in cabin["panes"].items()]
    glass = [piece("glass", with_skin_normals(curves, m, len(m["faces"]))) for pane in panes for m in (pane, g.mirrored(pane))]
    line = lambda name: seam(curves, stations, paths[name], paths["width"])
    return [exterior] + lining(airframe, cabin, "tub" if "deck_end" in cabin else "all") \
        + glass \
        + [piece("seam_grey", m) for name in seams for one in (line(name),) for m in (one, g.mirrored(one))] \
        + [piece("seam_grey", line(name)) for name in starboard_seams] \
        + [piece("seam_grey", g.mirrored(line(name))) for name in port_seams]


def cabin_top(airframe, cabin):
    """The lining above the sill: the posts, the roof and the upper half of the rear wall."""
    return lining(airframe, cabin, "top")


def lining(airframe, cabin, half):
    return cabin_lining(airframe, cabin, fuselage_curves(airframe), *fuselage_rings(airframe, cabin), half)


# The lining of the cabin: how far its two sides are inside the skin, how far
# it comes over the edges of a window, over its rear end, which the pilot sees
# at a flat angle, and over its front end, inches.
LINING = (0.15, 0.45)
LINING_END = 0.17
LIP = 0.7
END_LIP = 1.5
SMALL_LIP = 0.45
# The width and height of the skirting at the edge of the floor. The sun shines through a thin wall
# onto what is directly behind it, because of the bias of the shadow map. The skirting faces away from the sun.
SKIRTING = 2.4, 4.4
OVERLAP = 0.2


def cabin_lining(airframe, cabin, curves, stations, rings, part):
    """The inside of the cabin with an opening at each window: closed shells, since only the front of a face is drawn.

    `part` is "all", or what is below the sill, "tub", or above it, "top".
    """
    glazing = airframe["fuselage"]["glazing"]
    panes = [glazing[name] for name in cabin["panes"]]
    # The windshield has a small lip at its rear end too, where a large one widens the door post.
    def span(pane):
        lip = SMALL_LIP if pane is panes[0] else END_LIP
        return pane["lower"][0][0] + SMALL_LIP, pane["lower"][-1][0] - lip

    first, end = cabin_trim_range(airframe)[0], cabin["lining_end"]
    over = cabin.get("lip", LIP)
    crown = [pane["upper"][0][0] - SMALL_LIP for pane in panes if pane.get("over_crown")]
    ends = sorted({first, end, *crown} | {fs for pane in panes for fs in span(pane)})
    corners = {p[0] for pane in panes for edge in ("lower", "upper") for p in pane.get(edge, [])}
    theta = lambda fs, wl: fuselage_theta(curves, fs, wl)

    def opening(pane, fs):
        if pane is panes[0]:
            lower = theta(fs, g.polyline(pane["lower"], fs) + g.lerp(SMALL_LIP, LIP, g.smooth_step(first + 0.3, first + 7.3, fs)))
            upper = 90.0 if over_crown(pane, fs + SMALL_LIP) else theta(fs, g.polyline(pane["upper"], fs + SMALL_LIP))
            return min(lower, upper), upper
        near = (fs - SMALL_LIP, fs, fs + END_LIP)
        lower = max(g.polyline(pane["lower"], x) for x in near) + over
        if "upper" not in pane:
            return theta(fs, lower), 90.0
        upper = min(g.polyline(pane["upper"], x) for x in near) - over
        return theta(fs, min(lower, (lower + upper) / 2)), theta(fs, max(upper, (lower + upper) / 2))

    half = sum(BANDS) + 1

    def flat_width(fs, wl):
        """The half width of the flat faces of the skin."""
        k = min(max(bisect.bisect_right(stations, fs), 1), len(stations) - 1)
        share = (fs - stations[k - 1]) / (stations[k] - stations[k - 1])
        flat = [g.lerp3(a, b, share) for a, b in zip(rings[k - 1][:half], rings[k][:half])]
        return g.polyline([(p[2], p[1]) for p in flat], wl)

    def inside(fs, theta, inset):
        """A point inside the smooth skin and inside its flat faces, which cut the corners of the section."""
        x, y, z = on_skin(curves, stations, fs, theta, -inset)
        return x, 0.0 if abs(theta) == 90.0 else max(0.0, min(y, flat_width(fs, z) - inset)), z

    def strip(fs, lo, hi, count, inner, outer=None):
        """A section of the shell between two angles: up the outer side and down the inner one, `inner` inside the skin.

        `outer` is the number of faces of the outer side, `count` without it.
        """
        def side(inset, count):
            return evenly([inside(fs, g.lerp(lo, hi, k / 60), inset) for k in range(61)], count)
        return side(LINING[0], outer or count) + side(inner, count)[::-1]

    sill = lambda fs: theta(fs, g.polyline(glazing["sill"], fs))
    shells = []
    if part == "tub":
        # Nobody sees its outer side, which is inside the skin.
        rows = [first] + [fs for fs in stations if first + 0.05 < fs < end - 0.05] + [end]
        shells.append(g.loft([strip(fs, -90.0, sill(fs), 12, LINING[1], outer=2) for fs in rows]))
    for a, b in zip(ends, ends[1:]) if part != "tub" else ():
        open_here = [pane for pane in panes if span(pane)[0] <= a and b <= span(pane)[1]]
        # The points of two shells are not at the same places, so the shells overlap. Each gets
        # thin where it goes under the next, or the pilot sees its end stand out of the other.
        inner = lambda fs, a=a, b=b: LINING_END if fs < a or fs > b else LINING[1]
        a, b = max(a - OVERLAP, first), min(b + OVERLAP, end)
        rows = [a] + sorted(fs for fs in corners | set(stations) if a + 0.05 < fs < b - 0.05) + [b]
        # From below: each opening starts higher than the one before it.
        below = 12 if part == "all" or not open_here else 2
        lowest = (lambda fs: sill(fs) - 0.5) if part == "top" else lambda fs: -90.0
        edges = {fs: [lowest(fs)] + [t for pane in open_here for t in opening(pane, fs)] + [90.0] for fs in rows}
        for k in range(len(open_here) + 1):
            if k and over_crown(open_here[k - 1], (a + b) / 2 + SMALL_LIP):
                continue  # The pane goes over the top.
            shells.append(g.loft([strip(fs, edges[fs][2 * k], edges[fs][2 * k + 1], 5 if k else below, inner(fs)) for fs in rows]))
    outline = evenly([inside(end, -90.0 + 3.0 * k, LINING[0]) for k in range(61)], 24)
    if part != "all":
        # The half of the wall on one side of the sill, cut along it.
        wl = g.polyline(glazing["sill"], end)
        edge = [(end, 0.0, wl), (end, g.polyline([(p[2], p[1]) for p in outline], wl), wl)]
        outline = [p for p in outline if p[2] < wl] + edge[::-1] if part == "tub" else edge + [p for p in outline if p[2] > wl]
    wall = lambda fs: [(fs, y, z) for _, y, z in outline]
    shells.append(g.loft([wall(end - 0.6), wall(end)]))
    whole = []
    if part == "tub":
        # In a nose that rises ahead of it the floor rises too.
        level = lambda fs: max(cabin["floor"], curves["bottom"](fs) + 2.0)
        side = lambda fs, wl: max(flat_width(fs, wl) - LINING[1] + 0.1, 0.0)
        floor = lambda fs: [(fs, y * side(fs, low), low - (y == 0.0) * 0.5) for low in (level(fs),) for y in (1.0, -1.0, 0.0)]

        def skirting(fs):
            low, high = level(fs), level(fs) + SKIRTING[1]
            return [(fs, side(fs, low), low - 0.1), (fs, side(fs, high), high), (fs, max(side(fs, low) - SKIRTING[0], 0.0), low - 0.1)]

        shells.append(g.loft([skirting(fs) for fs in rows]))
        whole = [g.loft([floor(fs) for fs in rows]), deck(end - 0.6, wl, cabin["deck_end"], curves, flat_width)]
    return [piece("panel_charcoal", m) for m in [m for shell in shells for m in (shell, g.mirrored(shell))] + whole]


def deck(first, wl, last, curves, flat_width):
    """A lid on the tailcone inside its skin, from the waterline `wl` up to the crown."""
    crown = curves["section"](last)[1] + curves["section"](last)[5][0]
    rows = []
    for fs in g.subdivide([first, last - 1.0], 3.0):
        z = g.lerp(wl, crown, (fs - first) / (last - first)) - 0.2
        y = max(0.0, flat_width(fs, z) - LINING[0])
        rows.append([(fs, y, z), (fs, -y, z)])
    vertices = [p for row in rows for p in row] + [(last, 0.0, crown - 0.2)]
    n = 2 * len(rows)
    # The lid is closed below, so that its front is known to be up.
    vertices += [(fs, y, z - 0.1) for fs, y, z in vertices]
    top = [(k, k + 1, k + 3, k + 2) for k in range(0, n - 2, 2)] + [(n - 2, n - 1, n)]
    rim = [0, *range(2, n, 2), n, *range(n - 1, 0, -2)]
    under = [tuple(i + n + 1 for i in face[::-1]) for face in top]
    sides = [(b, a, a + n + 1, b + n + 1) for a, b in zip(rim, rim[1:] + rim[:1])]
    return {"vertices": vertices, "faces": top + under + sides}


def dashboard(airframe, cabin):
    """Opaque glare shield from the windshield base to the pilot-facing panel.

    Follow the cabin skin down to the keel to close the aft view into the
    cowling. The small inset keeps the outside livery clear of the insert.
    """
    front = cabin_trim_range(airframe)[0]
    aft = front + cabin["dash_depth"]
    stations, rings = fuselage_rings(airframe, cabin)
    vertices, faces, lips = [], [], None
    for fs, ring in zip(stations, rings):
        if not front <= fs <= aft:
            continue
        # Fit to the actual faces that the GPU draws. An independently
        # tessellated smooth ellipse can lie outside the chords of the skin.
        mid = (max(p[2] for p in ring) + min(p[2] for p in ring)) / 2
        inset = [(fs, y * .98, mid + (z - mid) * .98) for _, y, z in ring]
        crown = min(g.lerp(*cabin["glare_shield"], (fs-front)/(aft-front)), max(p[2] for p in inset) - .02)
        section = []
        for a, b in zip(inset, inset[1:] + inset[:1]):
            if a[2] <= crown:
                section.append(a)
            if (a[2] < crown < b[2]) or (b[2] < crown < a[2]):
                _, y, _ = g.lerp3(a, b, (crown-a[2])/(b[2]-a[2]))
                section.append((fs, y, crown))
        lip = [p for p in section if p[2] == crown]
        before, n = lips, len(vertices)
        vertices.extend([max(lip), min(lip)])
        lips = n, n + 1
        if before:
            faces.append((*before, n+1, n))
        elif cabin.get("apron"):
            arc = sorted((p for p in ring if p[2] > mid), key=lambda p: p[1])
            outline = lambda at: ([(at, y * .98, min(mid + (z - mid) * .98, crown)) for _, y, z in arc]
                                  + [(at, y * .998, mid + (z - mid) * .998) for _, y, z in reversed(arc)])
            # A closed solid, since only the front of a face is drawn.
            solid = g.loft([outline(fs), outline(fs + .2)])
            k = len(vertices)
            vertices.extend(solid["vertices"])
            faces.extend(tuple(k + i for i in face) for face in solid["faces"])
        if fs == aft:
            # The panel is seen from aft. Its perimeter meets the glare
            # shield, but no duplicate lower skin is needed around the bay.
            start = len(vertices)
            vertices.extend(section)
            faces.append(tuple(range(start, len(vertices))))
    return piece("panel_charcoal", {"vertices": vertices, "faces": faces})


def blister(airframe, cabin, centre, size, rake=0.0):
    """A flat streamlined fairing on the starboard fuselage skin, round something that comes out of it.

    `centre` is (FS, WL), `size` its length, height and how far it stands
    off the skin, `rake` how much it climbs per inch aft.
    """
    curves = fuselage_curves(airframe)
    stations, _ = fuselage_rings(airframe, cabin)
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


# --- wing and tail ----------------------------------------------------------

def tabulated(xs, zs):
    """A function z(x) of the chord fraction through heights in percent, smooth in the square root of x: a round nose."""
    at = g.smooth_curve([(math.sqrt(x / 100.0), z / 100.0) for x, z in zip(xs, zs)])
    return functools.lru_cache(maxsize=None)(lambda x: at(math.sqrt(min(max(x, 0.0), 1.0))))


@functools.lru_cache(maxsize=None)
def laminar_section(xs, half_thickness, design_lift):
    """`upper(x)`, `lower(x)` of a six-digit section: its thickness on the a = 1.0 mean line."""
    thickness = tabulated(xs, half_thickness)

    def camber(x):
        log = lambda v: v * math.log(v) if v > 0.0 else 0.0
        return -design_lift / (4.0 * math.pi) * (log(1.0 - x) + log(x))

    return (lambda x: camber(x) + thickness(x)), (lambda x: camber(x) - thickness(x))


def on_line(a, b, wl):
    """The station of the line through two points (FS, WL) at a waterline."""
    return a[0] + (wl - a[1]) * (b[0] - a[0]) / (b[1] - a[1])


def chord_point(station, x, lift=0.0):
    """The point at chord fraction `x` on a station's chord line, `lift` units above it."""
    return g.add(station["le"], g.add(g.scale(station["chord_dir"], x * station["chord"]), g.scale(station["up"], lift)))


def corner_setback(distance_from_tip, across, along):
    """How far a rounded tip corner pulls an edge back, a quarter ellipse `across` by `along`."""
    inside = min(1.0, max(0.0, 1.0 - distance_from_tip / across))
    return along * (1.0 - math.sqrt(1.0 - inside ** 2))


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


# --- propeller -----------------------------------------------------------

def propeller_part(airframe, pitch, blades=2, chord=6.0):
    """A propeller whose blades have a constant `pitch`, inches of advance for each turn, and its spinner."""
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

    def blade_station(r):
        t = r / tip_radius
        width = chord * math.sqrt(max(0.02, math.sin(math.pi * min(1.0, (t * 1.02) ** 0.75))))
        beta = math.atan2(pitch, 2 * math.pi * r)
        # The upper blade moves to the right; its leading edge leads and points forward.
        chord_dir = g.add(g.scale(LEFT, math.cos(beta)), g.scale(AFT, math.sin(beta)))
        return {
            "le": g.sub(g.add(hub, (0.0, 0.0, r)), g.scale(chord_dir, 0.35 * width)),
            "chord": width,
            "chord_dir": chord_dir,
            "up": g.add(g.scale(FORWARD, math.cos(beta)), g.scale(LEFT, math.sin(beta))),
            "section": g.naca4(0.03, 0.4, g.lerp(0.18, 0.06, t)),
        }

    # The first ring outside the spinner is far enough out that the faces to
    # it count as blade, and not as hub (`is_blade`, model/src/rotor.rs).
    outside = max(0.2, 1.26 * radius / tip_radius)
    radii = [radius * 0.6] + [tip_radius * f for f in (outside, 0.3, 0.42, 0.55, 0.68, 0.8, 0.9, 0.96, 0.99, 1.0)]
    first = g.surface([blade_station(r) for r in radii], chordwise=6)
    others = [g.transformed(first, lambda v: g.rotate_about(v, hub, FORWARD, 2 * math.pi * k / blades)) for k in range(1, blades)]
    return part("propeller", hub, [piece("aluminium", spinner)] + [piece("propeller_black", blade) for blade in (first, *others)],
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

