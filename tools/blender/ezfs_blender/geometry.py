"""Mesh building blocks for aircraft: pure functions over plain data.

Nothing here knows about Blender. A mesh is `{"vertices": [(x, y, z), ...],
"faces": [(i, j, k, ...), ...]}`; points are tuples in whatever frame and
unit the caller works in. Faces may be polygons of any size and need not be
consistently wound: the builder recomputes normals for closed shapes.
"""

import math


# --- vectors -------------------------------------------------------------

def add(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def scale(a, k):
    return (a[0] * k, a[1] * k, a[2] * k)


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def norm(a):
    return math.sqrt(dot(a, a))


def unit(a):
    return scale(a, 1.0 / norm(a))


def lerp(a, b, t):
    return a + (b - a) * t


def lerp3(a, b, t):
    return (lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t))


def rotate(v, axis, angle):
    """`v` rotated by `angle` radians about the unit vector `axis` (right-hand rule)."""
    c, s = math.cos(angle), math.sin(angle)
    return add(add(scale(v, c), scale(cross(axis, v), s)), scale(axis, dot(axis, v) * (1.0 - c)))


def rotate_about(point, pivot, axis, angle):
    return add(pivot, rotate(sub(point, pivot), axis, angle))


def perpendicular(axis):
    """Two unit vectors that with `axis` form a right-handed basis."""
    helper = (0.0, 0.0, 1.0) if abs(axis[2]) < 0.9 else (1.0, 0.0, 0.0)
    u = unit(cross(helper, axis))
    return u, cross(axis, u)


# --- interpolation -------------------------------------------------------

def polyline(points, x):
    """Piecewise-linear `y(x)` through `points`, held constant outside."""
    if x <= points[0][0]:
        return points[0][1]
    for (x0, y0), (x1, y1) in zip(points, points[1:]):
        if x <= x1:
            return lerp(y0, y1, (x - x0) / (x1 - x0))
    return points[-1][1]


def _pchip_slopes(xs, ys):
    """Slopes of the monotone cubic (Fritsch-Carlson) through the points."""
    n = len(xs)
    h = [xs[i + 1] - xs[i] for i in range(n - 1)]
    d = [(ys[i + 1] - ys[i]) / h[i] for i in range(n - 1)]
    if n == 2:
        return [d[0], d[0]]

    def end(h0, h1, d0, d1):
        m = ((2 * h0 + h1) * d0 - h0 * d1) / (h0 + h1)
        if m * d0 <= 0:
            return 0.0
        if d0 * d1 <= 0 and abs(m) > 3 * abs(d0):
            return 3 * d0
        return m

    inner = [
        0.0 if d[i - 1] * d[i] <= 0 else
        (3 * (h[i - 1] + h[i])) / ((2 * h[i] + h[i - 1]) / d[i - 1] + (h[i] + 2 * h[i - 1]) / d[i])
        for i in range(1, n - 1)
    ]
    return [end(h[0], h[1], d[0], d[1])] + inner + [end(h[-1], h[-2], d[-1], d[-2])]


def smooth_curve(points):
    """A function `y(x)`: the monotone cubic through `points`.

    It passes through every point and never overshoots, so outlines stay
    inside the measurements they were drawn from.
    """
    xs = [p[0] for p in points]
    ys = [p[1] for p in points]
    ms = _pchip_slopes(xs, ys)

    def at(x):
        if x <= xs[0]:
            return ys[0]
        if x >= xs[-1]:
            return ys[-1]
        i = max(k for k in range(len(xs) - 1) if xs[k] <= x)
        h = xs[i + 1] - xs[i]
        t = (x - xs[i]) / h
        return (
            (2 * t**3 - 3 * t**2 + 1) * ys[i]
            + (t**3 - 2 * t**2 + t) * h * ms[i]
            + (-2 * t**3 + 3 * t**2) * ys[i + 1]
            + (t**3 - t**2) * h * ms[i + 1]
        )

    return at


def subdivide(marks, max_step):
    """`marks` (ascending) with points added so no gap exceeds `max_step`."""
    out = [marks[0]]
    for a, b in zip(marks, marks[1:]):
        n = max(1, math.ceil((b - a) / max_step - 1e-9))
        out.extend(lerp(a, b, k / n) for k in range(1, n + 1))
    return out


# --- meshes --------------------------------------------------------------

def merge(*meshes):
    """One mesh holding all of `meshes`."""
    vertices, faces = [], []
    for mesh in meshes:
        base = len(vertices)
        vertices.extend(mesh["vertices"])
        faces.extend(tuple(base + i for i in face) for face in mesh["faces"])
    return {"vertices": vertices, "faces": faces}


def transformed(mesh, f):
    return {"vertices": [f(v) for v in mesh["vertices"]], "faces": mesh["faces"]}


def mirrored(mesh, axis=1):
    """`mesh` reflected through the plane where coordinate `axis` is zero."""
    def flip(v):
        return tuple(-c if i == axis else c for i, c in enumerate(v))
    return {
        "vertices": [flip(v) for v in mesh["vertices"]],
        "faces": [tuple(reversed(face)) for face in mesh["faces"]],
    }


def loft(rings, cap_start=True, cap_end=True, closed=True):
    """Skin over `rings`, each a list of the same number of points.

    With `closed`, each ring is a loop. The caps are single polygons.
    """
    n = len(rings[0])
    vertices = [p for ring in rings for p in ring]
    around = n if closed else n - 1
    faces = [
        (r * n + i, r * n + (i + 1) % n, (r + 1) * n + (i + 1) % n, (r + 1) * n + i)
        for r in range(len(rings) - 1)
        for i in range(around)
    ]
    if cap_start:
        faces.append(tuple(reversed(range(n))))
    if cap_end:
        faces.append(tuple(range((len(rings) - 1) * n, len(rings) * n)))
    return {"vertices": vertices, "faces": faces}


def revolve(profile, origin, axis, segments, cap_start=True, cap_end=True):
    """Lathe `profile`, a list of (distance along axis, radius), about `axis`.

    A radius of zero at either end closes the shape to a point.
    """
    axis = unit(axis)
    u, v = perpendicular(axis)
    vertices, rows = [], []
    for along, radius in profile:
        centre = add(origin, scale(axis, along))
        if radius <= 0.0:
            rows.append([len(vertices)])
            vertices.append(centre)
        else:
            rows.append(list(range(len(vertices), len(vertices) + segments)))
            vertices.extend(
                add(centre, add(scale(u, radius * math.cos(a)), scale(v, radius * math.sin(a))))
                for a in (2 * math.pi * k / segments for k in range(segments))
            )
    faces = []
    for a, b in zip(rows, rows[1:]):
        for k in range(segments):
            k1 = (k + 1) % segments
            if len(a) == 1 and len(b) == 1:
                continue
            if len(a) == 1:
                faces.append((a[0], b[k], b[k1]))
            elif len(b) == 1:
                faces.append((a[k], b[0], a[k1]))
            else:
                faces.append((a[k], b[k], b[k1], a[k1]))
    if cap_start and len(rows[0]) > 1:
        faces.append(tuple(reversed(rows[0])))
    if cap_end and len(rows[-1]) > 1:
        faces.append(tuple(rows[-1]))
    return {"vertices": vertices, "faces": faces}


def tube(path, section):
    """Sweep a constant cross-section along `path`.

    `section(i)` returns the ring's points relative to path point `i` (so it
    can orient or scale itself along the way).
    """
    return loft([[add(p, q) for q in section(i)] for i, p in enumerate(path)])


def ellipse(u, v, a, b, segments):
    """Points of an ellipse with semi-axes `a` along `u` and `b` along `v`."""
    return [
        add(scale(u, a * math.cos(t)), scale(v, b * math.sin(t)))
        for t in (2 * math.pi * k / segments for k in range(segments))
    ]


# --- aerofoils and lifting surfaces --------------------------------------

def naca4(camber, camber_position, thickness):
    """Functions `upper(x)`, `lower(x)` -> z for a NACA four-digit section.

    Arguments are fractions of chord (NACA 2412 is 0.02, 0.4, 0.12). The
    trailing edge is closed.
    """
    def half_thickness(x):
        return 5 * thickness * (
            0.2969 * math.sqrt(x) - 0.1260 * x - 0.3516 * x**2 + 0.2843 * x**3 - 0.1036 * x**4
        )

    def camber_line(x):
        if camber == 0.0:
            return 0.0
        if x < camber_position:
            return camber / camber_position**2 * (2 * camber_position * x - x * x)
        return camber / (1 - camber_position) ** 2 * (1 - 2 * camber_position + 2 * camber_position * x - x * x)

    return (
        lambda x: camber_line(x) + half_thickness(x),
        lambda x: camber_line(x) - half_thickness(x),
    )


def chord_fractions(x0, x1, count):
    """`count + 1` chordwise positions from `x0` to `x1`.

    Bunched towards the leading edge when the range starts there, where
    the section curves most.
    """
    if x0 <= 0.0:
        return [x0 + (x1 - x0) * (1 - math.cos(math.pi / 2 * k / count)) for k in range(count + 1)]
    return [lerp(x0, x1, k / count) for k in range(count + 1)]


def surface(stations, x0=0.0, x1=1.0, chordwise=12, cap_start=True, cap_end=True):
    """A lifting surface, or the part of one between two chord fractions.

    Each station is a dict:
      le         leading edge point
      chord      chord length
      chord_dir  unit vector from leading to trailing edge
      up         unit vector of positive thickness
      section    (upper, lower) as returned by `naca4`
      x0, x1     optional: this station's own chord fraction range

    Cutting a wing and its flap from the same stations with complementary
    ranges gives parts that meet exactly.
    """
    rings = []
    for st in stations:
        a, b = st.get("x0", x0), st.get("x1", x1)
        xs = chord_fractions(a, b, chordwise)
        upper, lower = st["section"]

        def point(x, z, st=st):
            return add(st["le"], add(scale(st["chord_dir"], x * st["chord"]), scale(st["up"], z * st["chord"])))

        top = [point(x, upper(x)) for x in xs]
        bottom = [point(x, lower(x)) for x in reversed(xs)]
        # A ring that starts on the leading edge shares that one point.
        rings.append(top + (bottom[:-1] if a <= 0.0 else bottom))
    return loft(rings, cap_start=cap_start, cap_end=cap_end)


# --- bodies --------------------------------------------------------------

def half_exponent(exponent, above):
    return exponent[above] if isinstance(exponent, tuple) else exponent


def superellipse_point(half_width, z_mid, top, bottom, exponent, theta):
    """Point (y, z) on a body cross-section, `theta` from -90 (keel) to +90 (crown) degrees.

    The section is two superellipse halves that meet at the height of
    greatest width, `z_mid`. `exponent` is one number, or a pair for the
    half below and the half above.
    """
    s, c = math.sin(math.radians(theta)), math.cos(math.radians(theta))
    height = (top - z_mid) if s >= 0 else (z_mid - bottom)
    exponent = half_exponent(exponent, s >= 0)
    y = half_width * abs(c) ** (2.0 / exponent)
    z = z_mid + math.copysign(height * abs(s) ** (2.0 / exponent), s)
    return y, z


def theta_at_height(z_mid, top, bottom, exponent, z):
    """The inverse of `superellipse_point` in z."""
    exponent = half_exponent(exponent, z >= z_mid)
    if z >= z_mid:
        ratio = min(1.0, (z - z_mid) / max(top - z_mid, 1e-9))
        return math.degrees(math.asin(ratio ** (exponent / 2.0)))
    ratio = min(1.0, (z_mid - z) / max(z_mid - bottom, 1e-9))
    return -math.degrees(math.asin(ratio ** (exponent / 2.0)))


def banded_ring(x, half_width, z_mid, top, bottom, exponent, heights, counts):
    """One closed cross-section at station `x`, split into bands by height.

    `heights` are ascending z values strictly between keel and crown where
    a row of points must lie (window sills, paint lines); `counts` gives
    the number of segments in each of the `len(heights) + 1` bands on one
    side. Returns the points right side keel-to-crown, then left side
    crown-to-keel, as (x, y, z).
    """
    span = top - bottom
    clamped = []
    floor = bottom + 0.02 * span
    for k, z in enumerate(heights):
        ceiling = top - 0.02 * span * (len(heights) - k)
        floor = min(max(z, floor), ceiling)
        clamped.append(floor)
        floor += 0.005 * span
    thetas = [-90.0] + [theta_at_height(z_mid, top, bottom, exponent, z) for z in clamped] + [90.0]
    side = []
    for (a, b), n in zip(zip(thetas, thetas[1:]), counts):
        side.extend(lerp(a, b, k / n) for k in range(n))
    side.append(90.0)
    right = [superellipse_point(half_width, z_mid, top, bottom, exponent, t) for t in side]
    left = [(-y, z) for y, z in reversed(right[1:-1])]
    return [(x, y, z) for y, z in right + left]


def band_of_face(index, counts):
    """Which band, and which side (+1 right, -1 left), face `index` around a `banded_ring` belongs to."""
    total = sum(counts)
    side = 1 if index < total else -1
    k = index if index < total else 2 * total - 1 - index
    for band, n in enumerate(counts):
        if k < n:
            return band, side
        k -= n
    raise ValueError(index)
