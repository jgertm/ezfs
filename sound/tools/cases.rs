//! What `compare` and `rhythm` share: an aircraft's cases, and the recordings
//! of the real one.

use crate::flights::{FRAME, Listeners, RATE};
use serde::Deserialize;
use sim::{Controls, DT, State, step};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Default, Deserialize)]
pub struct Recordings {
    pub recording: Vec<Recording>,
}

#[derive(Clone, Deserialize)]
pub struct Recording {
    pub power: String,
    pub place: String,
    pub video: String,
    pub from: f64,
    pub to: f64,
    /// The propeller's speed as heard, rev/min: the comparison has it too, so
    /// that the pitches are alike. At full power the governor holds it;
    /// without one, and at idle, the propeller's load is taken as its square.
    pub speed: Option<f64>,
    /// The airspeed at full power, m/s: the comparison flies at it. The best
    /// climb's if not given.
    pub airspeed: Option<f64>,
    /// How far the aircraft was, m, if far: the clip is then heard through as
    /// much air, which takes the high frequencies. Its place stays the
    /// camera's.
    pub distance: Option<f64>,
    /// The angle from the nose to the camera, degrees, if it is not where the
    /// game's is: a jet does not sound alike all round.
    pub angle: Option<f64>,
    /// The resonances of the camera and what holds it: Hz, dB and Q. The
    /// synthesizer's clip is heard through them too.
    #[serde(default)]
    pub colour: Vec<[f64; 3]>,
    /// Below this the camera hears little, Hz.
    pub low_cut: Option<f64>,
    /// The ground's reflection at the camera, which the synthesizer's clip
    /// has too.
    pub ground: Option<Ground>,
    /// What stands out in the recording: the page gives the level of each.
    #[serde(default, rename = "band")]
    pub bands: Vec<Stands>,
}

/// `sound::ground::Ground`: a table of the recording.
#[derive(Clone, Deserialize)]
pub struct Ground {
    pub microphone: f64,
    pub resistivity: f64,
    pub layer: Option<f64>,
    pub source: Vec<[f64; 3]>,
    pub air: Option<Air>,
}

/// `sound::ground::Air`: a table of the ground.
#[derive(Clone, Copy, Deserialize)]
pub struct Air {
    pub temperature: f64,
    pub turbulence: f64,
    pub flutter: f64,
}

impl Ground {
    pub fn heard(&self) -> sound::ground::Ground {
        let air = self.air.map(|a| sound::ground::Air { temperature: a.temperature, turbulence: a.turbulence, flutter: a.flutter });
        sound::ground::Ground { microphone: self.microphone, resistivity: self.resistivity, layer: self.layer, source: self.source.clone(), air }
    }
}

/// A band: its middle and width, Hz, the part of the clip that has it, s (all
/// if not given), and what makes it.
#[derive(Clone, Deserialize)]
pub struct Stands {
    pub at: f64,
    pub width: f64,
    pub during: Option<[f64; 2]>,
    pub cause: String,
}

impl Recordings {
    pub fn of(&self, power: &str, place: &str) -> Option<&Recording> {
        self.recording.iter().find(|r| (&*r.power, &*r.place) == (power, place))
    }
}

/// The recordings' sound, and what reads it.
#[derive(clap::Args)]
pub struct Audio {
    /// The files of the recordings, each <video>.audio (sound/defs.bzl).
    #[arg(long, num_args = 1.., requires = "ffmpeg")]
    recordings: Vec<PathBuf>,
    /// The ffmpeg program.
    #[arg(long)]
    ffmpeg: Option<PathBuf>,
}

/// A path as the target's own arguments give it, from the runfiles, or as a
/// person does, from where they are.
pub fn found(path: &Path) -> PathBuf {
    match std::env::var_os("BUILD_WORKING_DIRECTORY") {
        Some(dir) if !path.exists() => PathBuf::from(dir).join(path),
        _ => path.into(),
    }
}

impl Audio {
    pub fn given(&self) -> bool {
        !self.recordings.is_empty()
    }

    /// The recording's samples.
    pub fn of(&self, r: &Recording) -> Vec<f32> {
        let path = self
            .recordings
            .iter()
            .find(|p| p.file_stem().is_some_and(|s| *s == *r.video))
            .unwrap_or_else(|| panic!("{} is not among the recordings: name it in the aircraft's `videos`", r.video));
        let made = Command::new(found(self.ffmpeg.as_ref().expect("--ffmpeg")))
            .args(["-nostdin", "-v", "error", "-ss", &r.from.to_string(), "-t", &(r.to - r.from).to_string(), "-i"])
            .arg(found(path))
            .args(["-ac", "1", "-ar", &RATE.to_string(), "-f", "f32le", "-"])
            .output()
            .expect("ffmpeg");
        assert!(made.status.success(), "{}: {}", path.display(), String::from_utf8_lossy(&made.stderr));
        let x: Vec<f32> = made.stdout.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        let short = (r.to - r.from) - x.len() as f64 / RATE;
        assert!(short < 0.1, "{} ends {short:.1} s before {} s", r.video, r.to);
        x
    }
}

pub struct Case {
    pub power: &'static str,
    pub place: &'static str,
    pub frames: Vec<sound::Inputs>,
}

/// The aircraft held on its brakes at idle, and climbing at full power at
/// its speed of best climb or its recording's, each heard from both places.
pub fn cases(ac: &sim::Aircraft, listeners: &Listeners, list: &Recordings, seconds: f64) -> Vec<Case> {
    let day = flightlab::Day::STANDARD;
    // Near the speed of best climb: 4 m/s apart, near enough for a sound.
    let speeds: Vec<f64> = (7..100).map(|k| 4.0 * k as f64).collect();
    let rates = laps::parallel::map(&speeds, |_, v| {
        day.earth(|earth| {
            let t = flightlab::measure::climb(ac, earth, 300.0, *v, 1.0, 0.0);
            if t.converged { flightlab::measure::rate_of_climb(&t) } else { f64::MIN }
        })
    });
    let climb = speeds[(0..speeds.len()).max_by(|a, b| rates[*a].total_cmp(&rates[*b])).unwrap()];
    day.earth(|earth| {
        let site = flightlab::site();
        let idle = Controls { brake: 1.0, ..Controls::default() };
        let rest = State::at_rest(ac, earth, site.lat, site.lon, 0.0, &idle);
        let steps = (FRAME / DT).round() as usize;
        [("idle", "chase"), ("idle", "cockpit"), ("full", "chase"), ("full", "cockpit")].map(|(power, place)| {
            let mut ac = ac.clone();
            let speed = list.of(power, place).and_then(|r| r.speed);
            let airspeed = list.of(power, place).and_then(|r| r.airspeed).unwrap_or(climb);
            let governed = power == "full" && ac.rotor.governor.is_some();
            if let (true, Some(speed), Some(g)) = (governed, speed, ac.rotor.governor.as_mut()) {
                g.rpm = speed;
            }
            let (mut s, controls) = if power == "idle" {
                (rest, idle)
            } else {
                let full = flightlab::trim::trim(&ac, earth, &flightlab::trim::Problem::at_throttle(300.0, airspeed, 1.0));
                assert!(full.converged, "the climb did not trim at {airspeed:.0} m/s");
                (full.state, full.controls)
            };
            let mut frames = Vec::new();
            for i in 0..(seconds / DT) as usize {
                if i % steps == 0 {
                    let inside = place == "cockpit";
                    let at = if inside { listeners.cockpit(&s) } else { listeners.chase(&s, sim::telemetry(&ac, earth, &s).heading) };
                    let mut heard = session::sound::inputs(&ac, earth, &s, at, inside);
                    if let (false, Some(speed)) = (governed, speed) {
                        let k = speed * std::f64::consts::TAU / 60.0 / heard.shaft_speed;
                        heard.shaft_speed *= k;
                        heard.thrust *= k * k;
                        heard.torque *= k * k;
                    }
                    frames.push(heard);
                }
                s = step(&ac, earth, &s, &controls, DT);
            }
            Case { power, place, frames }
        }).into()
    })
}

impl Case {
    /// The case as heard from an angle from the nose, degrees, level with the
    /// aircraft and `ROUND` from it, by one who stands still.
    pub fn from_angle(&self, degrees: f64) -> Case {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let frames = self.frames.iter().map(|s| {
            let ([x, y, z], across) = (s.axis, s.axis[0].hypot(s.axis[1]).max(1e-9));
            let side = [-y / across, x / across, 0.0];
            sound::Inputs { listener: std::array::from_fn(|i| ROUND * (cos * [x, y, z][i] + sin * side[i])), listener_velocity: s.velocity.map(|v| -v), ..*s }
        });
        Case { power: self.power, place: self.place, frames: frames.collect() }
    }
}

/// How far from the hub, m: beyond the sources' distances from each other.
pub const ROUND: f64 = 30.0;

/// The case's sound as the synthesizer makes it, Pa, from the second on, when
/// the voices have settled.
pub fn heard(ac: &sound::Aircraft, c: &Case) -> Vec<f32> {
    let mut synth = sound::Synth::new(RATE);
    let per_frame = (RATE * FRAME).round() as usize;
    let mut pa = vec![0.0f32; c.frames.len() * per_frame];
    for (inputs, block) in c.frames.iter().zip(pa.chunks_mut(per_frame)) {
        synth.render(&sound::mixed(ac, inputs), block);
    }
    pa.split_off((RATE as usize).min(pa.len() / 2))
}
