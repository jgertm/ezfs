//! Hands-off pitch trim for a level air path at the present speed and power.
//! Solve for angle of attack and tab position on a copy of the aircraft.
use glam::{DQuat, DVec3};
use sim::{Aircraft, Controls, Earth, State};

pub fn tab(ac: &Aircraft, earth: &Earth, state: &State, controls: Controls) -> Option<f64> {
    let t = sim::telemetry(ac, earth, state);
    if t.on_ground || t.stalled || state.crashed || t.tas < 5.0 {
        return None;
    }
    let ned = sim::geodesy::ned_frame(t.lat, t.lon);
    let heading = DQuat::from_rotation_z(t.heading);
    let velocity = ned * (heading * DVec3::X * t.tas + earth.weather.wind);
    let residual = |alpha: f64, tab: f64| {
        let c = Controls { pitch: 0.0, trim: tab, ..controls };
        let mut sample = State {
            vel: velocity,
            att: ned * heading * DQuat::from_rotation_y(alpha),
            omega: DVec3::ZERO,
            ..*state
        };
        for _ in 0..32 {
            let evaluation = sim::rates(ac, earth, &sample, &c).evaluation;
            sample = sim::dynamics::relaxed(ac, &sample, &evaluation, 0.02);
        }
        let rates = sim::rates(ac, earth, &sample, &c);
        ((ned.conjugate() * rates.acceleration).z, rates.angular_acceleration.y)
    };
    let mut alpha = t.alpha.clamp(-0.1, 0.24);
    let mut trim = controls.trim;
    for _ in 0..10 {
        let (z, moment) = residual(alpha, trim);
        if z.abs() < 0.025 && moment.abs() < 0.002 {
            return Some(trim);
        }
        let (az, am) = residual(alpha + 0.001, trim);
        let (tz, tm) = residual(alpha, trim + 0.001);
        let (az, am, tz, tm) = (az-z, am-moment, tz-z, tm-moment);
        let det = az * tm - tz * am;
        if !det.is_finite() || det.abs() < 1e-12 { break; }
        alpha = (alpha + 0.001 * (tz * moment - tm * z) / det).clamp(-0.2, 0.28);
        trim = (trim + 0.001 * (am * z - az * moment) / det).clamp(-1.0, 1.0);
    }
    None
}
