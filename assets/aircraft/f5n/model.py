"""Original clean F-5N mesh, in metres aft, right and up from the nose."""
import math
from flightsim_blender import geometry as g


def shell(profile, offset=0, caps=True):
    rings = []
    for x, top, bottom, width in profile:
        rings.append([(x, offset + width * math.cos(i * math.tau / 32),
                       (top + bottom + (top - bottom) * math.sin(i * math.tau / 32)) / 2)
                      for i in range(32)])
    return g.loft(rings, cap_start=caps, cap_end=caps)


def build(airframe):
    parts = []
    lights = []
    def add(name, mesh, material="skin", pivot=(0, 0, 0), motion=None):
        parts.append(dict(name=name, parent=None, pivot=pivot, articulation=motion,
                          meshes=[dict(material=material, **mesh)]))

    profile = airframe["profile"]
    add("radome", shell(profile[:2]), "radome")
    add("fuselage", shell(profile[1:]))
    add("canopy", shell([(2.9,.43,.41,.12),(3.65,.99,.42,.42),(4.3,1.13,.5,.51),
                         (4.95,1.04,.55,.48),(5.7,.66,.62,.29)]), "glass")
    add("canopy_bow", shell([(3.67,1.005,.42,.431),(3.72,1.019,.43,.438)], caps=False), "radome")
    add("dorsal_spine", shell([(5.1,.86,.56,.32),(6.3,.82,.56,.30),
                               (9.6,.71,.52,.21),(11.1,.62,.48,.14)]))
    for surface in airframe["aero"]["surface"]:
        vertical = surface["span_axis"] == "wl"
        root, tip = surface["stations"]
        extent = tip[2 if vertical else 1] - root[2 if vertical else 1]

        def station(distance, side):
            t = distance / extent
            x, y, z = g.lerp3(root[:3], tip[:3], t)
            chord = g.lerp(root[3], tip[3], t)
            return dict(le=(x, y*side, z), chord=chord, chord_dir=(1,0,0),
                        up=(0,-1,0) if vertical else (0,0,1), section=g.naca4(0,.4,.06))

        for side in ([1] if vertical else [1,-1]):
            suffix = "" if vertical else ("_right" if side == 1 else "_left")
            sections = [(0, extent, "rudder" if vertical else "elevator"+suffix)]
            if surface["name"] == "wing":
                sections = [(0,.8,None),(.8,2.45,"flap"+suffix),(2.45,4.05,"aileron"+suffix)]
            for i,(lo,hi,moving) in enumerate(sections):
                # Generate right-side meshes and reflect to keep outward winding.
                pair = [station(d, 1) for d in (lo,hi)]
                def skin(a,b):
                    mesh = g.surface(pair,a,b)
                    return mesh if side == 1 else g.mirrored(mesh)
                add(surface["name"]+suffix+str(i),skin(0,.65 if moving else 1))
                if moving:
                    ends = [g.add(st["le"],(st["chord"]*.65,0,0)) for st in pair]
                    ends = [(x,y*side,z) for x,y,z in ends]
                    axis = g.scale(g.sub(ends[1],ends[0]), -1 if vertical else side)
                    add(moving,skin(.65,1),pivot=ends[0],
                        motion=dict(airframe["parts"][moving],axis=axis))
    for side, sign in [("left",-1),("right",1)]:
        y = sign * .48
        add("nozzle_"+side, g.revolve([(0,.46),(.55,.39),(.55,.31),(.38,.29)],
                                       (13.85,y,0),(1,0,0),32), "metal")
        add("intake_"+side, shell([(4.9,.36,-.34,.18),(5.3,.45,-.41,.23),
                                   (8.3,.5,-.52,.23)],sign*.77))
        add("inlet_"+side, shell([(4.89,.29,-.27,.145),(4.91,.30,-.28,.15)],sign*.77),"dark")
        lights.append(dict(fixture=dict(kind="position",side=side), position=[sign*4.05,-.09,8.65],
                           axis=[0,0,-1],switch="exterior",source="Estimated wingtip location"))
    for name,x,y in [("nose",3.5,0),("left",8.35,-1.6),("right",8.35,1.6)]:
        pivot=(x,y,-.15)
        axis = (0,-1,0) if y == 0 else (-math.copysign(1,y),0,0)
        motion=dict(airframe["parts"][name+"_strut"],axis=axis)
        leg=g.revolve([(0,.064),(1.08,.052)],pivot,(0,0,-1),12)
        wheel=g.revolve([(-.095,.24),(-.065,.29),(.065,.29),(.095,.24)],(x,y,-1.23),(0,1,0),24)
        add(name+"_strut",leg,"metal",pivot,motion)
        add(name+"_wheel",wheel,"dark",pivot)
        parts[-1]["parent"] = name+"_strut"
    lights.append(dict(fixture=dict(kind="beam",peak=100000,half=6),position=[0,-.5,3.5],
                       axis=[0,-.07,-.998],switch="landing",source="Estimated nose light"))
    return dict(name="f5n",unit_scale=1,parts=parts,
                materials=airframe["livery"]["materials"],
                metadata=dict(name=airframe["name"],icao_type="F5",units="metres, radians",
                              axes="x right, y up, z aft",origin="nose",reference_cg=[0,0,7.65],
                              reference_weight_kg=6200,ground_y=-1.52,ground_pitch=0,
                              pilot_eye=[0,1.02,4.0],controls=airframe["controls"],
                              lights=lights,sources=dict(outline="NAVAIR F-5 Tiger II")))
