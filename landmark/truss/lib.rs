//! Two side trusses joined over the traffic. Each panel station gives the
//! lower and upper chords at both faces, in the surveyed tangent plane.
use glam::DVec3;
use landmark_format::{
    mesh::Model,
    plan::Plan,
};
use serde::Deserialize;

const SILVER_GREY: u8 = 53;

#[derive(Deserialize)]
pub struct Bay {
    pub lower: Vec<[DVec3; 2]>,
    pub upper: Vec<[DVec3; 2]>,
    pub through: bool,
}

pub fn model(plan: Plan, bays: &[Bay], width: f64, tolerance: f64) -> Model {
    let mut model = Model {
        origin: plan.origin(),
        tolerance: tolerance as f32,
        lines: vec![],
        templates: vec![],
        sweeps: vec![],
    };
    let mut member = gantry::members(
        &mut model,
        plan.east(),
        plan.up(),
        tolerance,
        SILVER_GREY,
    );
    for bay in bays {
        let panels = bay.lower.len() - 1;
        // At distant levels the individual diagonals merge. Keep the
        // change of direction at each cantilever pier and its open silhouette.
        let coarse = tolerance >= 4.;
        if coarse && !bay.through {
            continue;
        }
        let stride = if coarse { (panels / 4).max(1) } else { 1 };
        let mut stations: Vec<_> = (0..panels).step_by(stride).collect();
        stations.push(panels);
        for w in stations.windows(2) {
            let (a, b) = (w[0], w[1]);
            for side in 0..2 {
                let lo = |i: usize| plan.position(bay.lower[i][side]);
                let hi = |i: usize| plan.position(bay.upper[i][side]);
                member(hi(a), hi(b), width, width);
                if !coarse {
                    member(lo(a), lo(b), width, width);
                    let (from, to) = if a % 2 == 0 {
                        (lo(a), hi(b))
                    } else {
                        (hi(a), lo(b))
                    };
                    member(from, to, width * 0.6, width * 0.6);
                }
                if a == 0 || (!coarse && bay.through) {
                    member(lo(a), hi(a), width, width);
                }
            }
            if bay.through && (!coarse || a == 0) {
                member(
                    plan.position(bay.upper[a][0]),
                    plan.position(bay.upper[a][1]),
                    width,
                    width,
                );
            }
        }
    }
    drop(member);
    model
}
