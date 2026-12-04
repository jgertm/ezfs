"""Check actual exported skin winding from above, below and chase directions."""
import sys

import glb
from flightsim_blender import geometry as g


def hit(origin, direction, triangle):
    a, b, c = triangle
    e1, e2 = g.sub(b, a), g.sub(c, a)
    h = g.cross(direction, e2)
    det = g.dot(e1, h)
    if abs(det) < 1e-10:
        return None
    s = g.sub(origin, a)
    u = g.dot(s, h) / det
    q = g.cross(s, e1)
    v = g.dot(direction, q) / det
    t = g.dot(e2, q) / det
    if 0 <= u <= 1 and 0 <= v and u + v <= 1 and t > 0:
        return t, det
    return None


def check(path):
    model = glb.load(path)
    nodes = glb.nodes(model)
    for side, sign, lens in [('right', 1, 'nav_green'), ('left', -1, 'nav_red')]:
        node = nodes['wing_' + side]
        assert lens in node['materials'], side + ' navigation lens missing'
        triangles = [[node['vertices'][i] for i in face] for face in node['faces']]
        # Stay within solid fairing skin, inboard of the small light lens.
        for span in (4.2, 4.35, 4.45):
            target = (sign * span, .18, 5.4)
            for view in ((0, 1, 0), (0, -1, 0), (.35 * sign, 1, 1), (.35 * sign, -1, 1)):
                origin = g.add(target, g.scale(view, 3))
                direction = g.scale(view, -1)
                hits = [h for t in triangles if (h := hit(origin, direction, t)) is not None]
                assert hits, (side, span, view, 'missing skin')
                assert min(hits)[1] > 0, (side, span, view, 'nearest skin faces inward')
    for material in model['json']['materials']:
        if material['name'] == 'paint_base':
            assert not material.get('doubleSided', False)
            assert material.get('alphaMode', 'OPAQUE') == 'OPAQUE'
    print('Both solid wingtips face outward in 24 above/below/chase rays; lenses retained.')


if __name__ == '__main__':
    check(sys.argv[1])
