//! What choosing the landmarks costs a frame, on this machine's CPU:
//! the list the page loads, and ten and a hundred thousand made up over
//! the region, from a camera looking out and one looking down,
//! walked as a tree by the scene's traversal and, for comparison, tested
//! one by one as the page did before it had the tree. Printed, not
//! tested. In no suite:
//!
//!     bazelisk run -c opt //landmark:traversal_bench -- --index "$PWD/bazel-out/k8-fastbuild/bin/assets/landmarks/landmarks.json"
//!
//! The made-up landmarks stand on a grid 2 km apart, 100 by 100, moved
//! off it by the plastic sequence (Roberts, "The unreasonable
//! effectiveness of quasirandom sequences", 2018): spread evenly, and
//! the same every run, with no random numbers.

use std::hint::black_box;
use std::path::PathBuf;
use std::time::Instant;

use clap::Parser;
use geodesy::Geodetic;
use glam::{DQuat, DVec3};
use landmark::index::{self, Entry, Index, owner};

#[derive(Parser)]
struct Cli {
    /// The list of landmarks the page loads.
    #[arg(long)]
    index: PathBuf,
    /// How many times to walk each, for the mean.
    #[arg(long, default_value_t = 2000)]
    rounds: u32,
}

/// A camera `height` m over Palo Alto's runway, looking north-west over
/// the bay and down by `down` degrees, 70 degrees of 720 pixels.
fn eye(height: f64, down: f64) -> scene::Eye {
    let at = geodesy::to_ecef(Geodetic::from_degrees(37.4611, -122.1150, height));
    let up = at.normalize();
    let east = DVec3::Z.cross(up).normalize();
    let north = up.cross(east);
    let down = down.to_radians();
    let forward = ((north - east).normalize() * down.cos() - up * down.sin()).normalize();
    let right = forward.cross(up).normalize();
    let up = right.cross(forward);
    scene::Eye {
        position: at,
        rotation: DQuat::from_mat3(&glam::DMat3::from_cols(right, up, -forward)),
        fov_y: 70f64.to_radians(),
        aspect: 16.0 / 9.0,
        pixels: 720.0,
    }
}

/// `count` landmarks like the Dumbarton Bridge's levels, 20 to 400 m
/// across, over the 200 km about the runway.
fn made_up(template: &Entry, count: usize) -> Vec<Entry> {
    // The plastic number's sequence in two dimensions.
    let g = 1.324_717_957_244_746_f64;
    let (a1, a2) = (1.0 / g, 1.0 / (g * g));
    (0..count)
        .map(|n| {
            let (u, v) = ((0.5 + a1 * n as f64).fract(), (0.5 + a2 * n as f64).fract());
            let size = 20.0 + 380.0 * ((0.5 + a1 * 7.0 * n as f64).fract());
            // 200 km square: 1.8 degrees of latitude, 2.26 of longitude.
            let at = geodesy::to_ecef(Geodetic::from_degrees(37.4611 + (v - 0.5) * 1.8, -122.1150 + (u - 0.5) * 2.26, size / 4.0));
            let frame = geodesy::local(at).frame;
            let half = [frame * DVec3::new(size / 2.0, 0.0, 0.0), frame * DVec3::new(0.0, size / 4.0, 0.0), frame * DVec3::new(0.0, 0.0, size / 4.0)];
            let radius = half.iter().map(|h| h.length_squared()).sum::<f64>().sqrt();
            let tile = owner(at, radius);
            Entry {
                name: format!("made up {n}"),
                centre: at.to_array(),
                half: half.map(|h| h.to_array()),
                radius,
                thickness: size / 4.0,
                tile: [tile.level as u32, tile.x, tile.y],
                ..template.clone()
            }
        })
        .collect()
}

/// The page's choice before the tree: every landmark tested.
fn one_by_one(index: &Index, eye: &scene::Eye) -> usize {
    let focal = eye.focal();
    let mut drawn = 0;
    for entry in &index.landmarks {
        let per_metre = focal / entry.distance(eye.position).max(1.0);
        if entry.visible(per_metre) && eye.sees(entry.centre(), entry.radius) {
            black_box(entry.level(per_metre));
            drawn += 1;
        }
    }
    drawn
}

fn walked(index: &Index, view: &scene::View) -> usize {
    let tree = index::Tree { index, status: |_, _| scene::Status::Ready, only: None };
    scene::traverse(&tree, view, index::FLAT_ENOUGH, scene::Limits::default()).draws.len()
}

fn time(rounds: u32, mut f: impl FnMut() -> usize) -> (f64, usize) {
    let mut drawn = 0;
    let start = Instant::now();
    for _ in 0..rounds {
        drawn = black_box(f());
    }
    (start.elapsed().as_secs_f64() * 1000.0 / rounds as f64, drawn)
}

fn main() {
    let cli = Cli::parse();
    let real = Index::from_json(&std::fs::read_to_string(&cli.index).expect("the index")).expect("an index");
    let template = Entry { lights: None, levels: real.landmarks[0].levels.clone(), ..real.landmarks[0].clone() };
    let many = Index::new(made_up(&template, 10_000), Vec::new());
    let more = Index::new(made_up(&template, 100_000), Vec::new());
    for (camera, eye) in [("300 m up, looking out over the bay", eye(300.0, 0.0)), ("1 km up, looking down at the runway", eye(1000.0, 89.0))] {
        println!("{camera}:");
        let view = eye.view();
        for (name, index) in [("the page's list", &real), ("10,000 made up", &many), ("100,000 made up", &more)] {
            let (flat, flat_drawn) = time(cli.rounds, || one_by_one(index, &eye));
            let (tree, tree_drawn) = time(cli.rounds, || walked(index, &view));
            println!(
                "  {name}: {} landmarks in {} cells; one by one {flat_drawn} in sight in {flat:.4} ms, walked {tree_drawn} in {tree:.4} ms",
                index.landmarks.len(),
                index.cells.len()
            );
        }
    }
}
