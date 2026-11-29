//! A rail-mounted ship-to-shore crane with a raised boom. Coordinates in
//! its survey frame are across the rails, along the boom, and up in metres.
use glam::{DVec2, DVec3};
use landmark_format::{
    mesh::{Model, Ring, Sweep, Template, TemplateVertex},
    plan::Plan,
};
use serde::Deserialize;

const STRUCTURAL_WHITE: u8 = 54;
const SILVER_GREY: u8 = 53;

#[derive(Deserialize)]
pub struct Gantry {
    pub centre: [f64; 2],
    pub across: [f64; 2],
    pub inland: [f64; 2],
    pub ground: f64,
    pub rails: [f64; 2],
    pub legs: [f64; 2],
    pub leg_width: f64,
    pub deck_z: f64,
    pub deck: [f64; 2],
    pub deck_depth: f64,
    pub boom_tip: [f64; 3],
    pub boom_width: f64,
    pub mast_z: f64,
    pub house: [[f64; 3]; 2],
    /// Published horizontal reach from the waterside rail, metres.
    pub outreach: f64,
    pub pale: bool,
}

pub fn build(model: &mut Model, plan: Plan, c: &Gantry) {
    let centre = DVec2::from_array(c.centre);
    let across = DVec2::from_array(c.across);
    let inland = DVec2::from_array(c.inland);
    let point = |x: f64, y: f64, z: f64| {
        plan.position((centre + x * across + y * inland).extend(c.ground + z))
    };
    let tolerance = model.tolerance as f64;
    let mut beam = members(
        model,
        plan.east() * across.x + plan.north() * across.y,
        plan.up(),
        c.leg_width,
        if c.pale {
            STRUCTURAL_WHITE
        } else {
            SILVER_GREY
        },
    );
    // Once neither side of the raised jib can be resolved, retain
    // just the portal, trolley runway and a single raised member.
    if tolerance >= c.boom_width {
        let x = (c.legs[0] + c.legs[1]) / 2.;
        for y in c.rails {
            beam(
                point(x, y, 0.),
                point(x, y, c.deck_z),
                c.leg_width,
                c.leg_width,
            );
        }
        beam(
            point(x, c.deck[0], c.deck_z),
            point(x, c.deck[1], c.deck_z),
            c.leg_width,
            c.deck_depth,
        );
        let [tx, ty, tz] = c.boom_tip;
        beam(
            point(x, c.rails[0], c.deck_z),
            point(tx, ty, tz),
            c.leg_width,
            c.leg_width,
        );
        return;
    }
    for &x in &c.legs {
        for &y in &c.rails {
            beam(
                point(x, y, 0.),
                point(x, y, c.deck_z),
                c.leg_width,
                c.leg_width,
            );
        }
        beam(
            point(x, c.deck[0], c.deck_z),
            point(x, c.deck[1], c.deck_z),
            c.leg_width,
            c.deck_depth,
        );
    }
    for y in c.rails {
        beam(
            point(c.legs[0], y, c.deck_z),
            point(c.legs[1], y, c.deck_z),
            c.deck_depth,
            c.leg_width,
        );
    }
    let [tx, ty, tz] = c.boom_tip;
    // The measured tip and rail determine the raised angle. The nominal
    // reach constrains where the working boom starts along the runway.
    let pivot_z = tz
        - (c.outreach * c.outreach - (ty - c.rails[0]).powi(2))
            .max(0.)
            .sqrt();
    let pivot_z = pivot_z.max(c.deck_z - c.deck_depth);
    for sign in [-1., 1.] {
        let x = tx + sign * c.boom_width / 2.;
        let tip = point(x, ty, tz);
        beam(point(x, c.rails[0], pivot_z), tip, c.leg_width, c.leg_width);
        let mast = point(x, c.rails[0], c.mast_z);
        beam(
            point(x, c.rails[0], c.deck_z),
            mast,
            c.leg_width,
            c.leg_width,
        );
        if tolerance < c.boom_width {
            beam(
                mast,
                point(x, c.deck[1], c.deck_z),
                c.leg_width,
                c.leg_width,
            );
        }
    }
    beam(
        point(tx - c.boom_width / 2., ty, tz),
        point(tx + c.boom_width / 2., ty, tz),
        c.leg_width,
        c.leg_width,
    );
    let [a, b] = c.house;
    let (x, y) = ((a[0] + b[0]) / 2., (a[1] + b[1]) / 2.);
    beam(
        point(x, y, a[2]),
        point(x, y, b[2]),
        b[0] - a[0],
        b[1] - a[1],
    );
}

/// Emit the painted box sections of a crane or the solid concrete at a wharf.
pub fn members(
    model: &mut Model,
    horizontal: DVec3,
    vertical: DVec3,
    cap_threshold: f64,
    surface: u8,
) -> impl FnMut(DVec3, DVec3, f64, f64) + '_ {
    let template = model.templates.len() as u16;
    let mut vertices = Vec::new();
    let mut edges = Vec::new();
    for (a, b, n) in [
        ([-1., -1.], [1., -1.], [0., -1., 0.]),
        ([1., -1.], [1., 1.], [1., 0., 0.]),
        ([1., 1.], [-1., 1.], [0., 1., 0.]),
        ([-1., 1.], [-1., -1.], [-1., 0., 0.]),
    ] {
        let i = vertices.len() as u16;
        for [u, v] in [a, b] {
            vertices.push(TemplateVertex {
                u,
                v,
                normal: n,
                material: surface,
                light: 1.,
                across: u,
            });
        }
        edges.push([i + 1, i]);
    }
    let mut cap_vertices = vertices.clone();
    for v in &mut cap_vertices {
        v.normal = [0., 0., 1.];
    }
    model.templates.push(Template {
        vertices,
        edges: edges.clone(),
    });
    model.templates.push(Template {
        vertices: cap_vertices,
        edges,
    });

    move |a: DVec3, b: DVec3, width: f64, depth: f64| {
        let axis = (b - a).normalize();
        let right = if axis.dot(horizontal).abs() < 0.95 {
            (horizontal - axis * axis.dot(horizontal)).normalize()
        } else {
            vertical
        };
        let up = right.cross(axis).normalize();
        let rings: Vec<Ring> = [a, b]
            .into_iter()
            .map(|p| Ring {
                anchor: (p - model.origin).as_vec3(),
                right: right.as_vec3(),
                up: up.as_vec3(),
                half: [(width / 2.) as f32, (depth / 2.) as f32],
                along: (p - a).length() as f32,
                light: 1.,
                shape: vec![],
                sky: vec![],
            })
            .collect();
        if width > cap_threshold && depth > cap_threshold {
            let rim = rings[1].clone();
            let mut middle = rim.clone();
            middle.half = [0., 0.];
            model.sweeps.push(Sweep {
                template: template + 1,
                reach: 0.,
                rings: vec![rim, middle],
            });
        }
        model.sweeps.push(Sweep {
            template,
            reach: ((b - a).length() / 2.) as f32,
            rings,
        });
    }
}
pub mod container;
