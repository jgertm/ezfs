//! Light through the air, integrated on the CPU at any set of
//! wavelengths: the reference the renderer's atmosphere
//! (`render/shaders/atmosphere.wgsl`) is held to.
//!
//! It is the renderer's model, the same physics with finer steps: single
//! scattering by air and aerosol of the sun's light, all higher orders
//! by Hillaire's (2020) isotropic Ψms, and a ground of reflectance
//! `GROUND_ALBEDO` under a spherical atmosphere of radius `RADIUS`. The
//! sun is a point. What it computes is a transfer: light per unit of the
//! sun's light outside the atmosphere at each wavelength, per steradian
//! for a radiance. `crate::atmosphere::colour_of` turns that into
//! colour over the whole spectrum, `crate::atmosphere::weights` at the
//! renderer's samples; `//sky:spectral_test` compares the two.
//!
//! Every geometric quantity, the column of each constituent along a
//! path, is worked out once and shared by all wavelengths, which is what
//! makes integrating hundreds of them affordable.

use std::f64::consts::PI;

use crate::atmosphere::Medium;

/// The radius of sea level, m: the renderer's R_TABLES, the IUGG mean
/// radius R1.
pub const RADIUS: f64 = 6_371_008.8;

/// The reflectance of the ground: the renderer's.
pub const GROUND_ALBEDO: f64 = 0.15;

/// Densities by height, every `PROFILE_STEP` metres, to interpolate.
const PROFILE_STEP: f64 = 10.0;

/// Columns towards the top through the air, aerosol and ozone, at
/// `COLUMN_R` heights by `COLUMN_MU` cosines, in Bruneton's (2017)
/// parametrisation of the transmittance table.
const COLUMN_R: usize = 256;
const COLUMN_MU: usize = 1024;

/// The Ψms table: heights, quadratically spaced from sea level to the
/// top, by cosines of the sun from the zenith, quadratically spaced
/// either side of the horizon, where Ψms changes fastest.
const MS_HEIGHTS: usize = 32;
const MS_MUS: usize = 129;
const MS_EVERY_UP_TO: usize = 64;
const MS_EVERY: usize = 5;
/// Steps along a line of sight for the light of the sky.
const STEPS: usize = 320;

pub fn rayleigh_phase(nu: f64) -> f64 {
    3.0 / (16.0 * PI) * (1.0 + nu * nu)
}

/// Cornette and Shanks (1992), as the renderer has it.
pub fn mie_phase(nu: f64, g: f64) -> f64 {
    let k = 3.0 / (8.0 * PI) * (1.0 - g * g) / (2.0 + g * g);
    k * (1.0 + nu * nu) / (1.0 + g * g - 2.0 * g * nu).max(1e-6).powf(1.5)
}

/// Distance from radius r at cosine mu to the sphere of `radius`
/// outwards; None if the ray misses it.
fn to_sphere(r: f64, mu: f64, radius: f64) -> Option<f64> {
    let disc = r * r * (mu * mu - 1.0) + radius * radius;
    (disc >= 0.0).then(|| -r * mu + disc.sqrt())
}

/// Distance to the ground; None if the ray misses it.
fn to_ground(r: f64, mu: f64) -> Option<f64> {
    let disc = r * r * (mu * mu - 1.0) + RADIUS * RADIUS;
    (disc >= 0.0 && mu < 0.0).then(|| (-r * mu - disc.sqrt()).max(0.0))
}

/// `f` of 0 to n, in order, over the tool's threads (`laps::parallel`).
fn parallel<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    laps::parallel::map_range(n, f)
}

/// The atmosphere of a medium, ready to integrate light through.
pub struct Sky {
    pub medium: Medium,
    profile: Vec<[f64; 3]>,
    columns: Vec<[f64; 3]>,
    ms_heights: Vec<f64>,
    /// Ψms at each height and cosine, at each of the medium's
    /// wavelengths.
    ms: Vec<Vec<f64>>,
    /// Light the air scatters towards the eye by molecules is multiplied
    /// by these: 1 but to reproduce the renderer's old three-channel
    /// method.
    pub rayleigh_to_eye: Vec<f64>,
}

/// A transfer at each wavelength.
pub type Transfer = Vec<f64>;

/// A line of sight cut into steps, short near the eye: what the air of
/// each step scatters, and how much of that reaches the eye, at each
/// wavelength asked for. None of it depends on where the sun is, so one
/// path serves every sun and every azimuth about the vertical.
pub struct Path {
    /// To the ground or the top of the atmosphere, m.
    length: f64,
    ground: bool,
    /// The middle of each step: its distance and its radius.
    at: Vec<(f64, f64)>,
    /// By step and wavelength: scattering by molecules and by aerosol,
    /// 1/m, and the length of the step as the eye sees it through the
    /// air between, m.
    rayleigh: Vec<f64>,
    mie: Vec<f64>,
    through: Vec<f64>,
    /// Of the whole path.
    transmittance: Vec<f64>,
}

impl Path {
    /// The transmittance of the whole path, at each wavelength it was
    /// made for.
    pub fn transmittance(&self) -> &[f64] {
        &self.transmittance
    }
}

impl Sky {
    pub fn new(medium: Medium) -> Sky {
        let n = (medium.top / PROFILE_STEP) as usize + 2;
        let profile = (0..n).map(|i| medium.density(i as f64 * PROFILE_STEP)).collect();
        let rayleigh_to_eye = vec![1.0; medium.wavelengths.len()];
        let mut sky = Sky {
            medium,
            profile,
            columns: Vec::new(),
            ms_heights: (0..MS_HEIGHTS).map(|i| (i as f64 / (MS_HEIGHTS - 1) as f64).powi(2)).collect(),
            ms: Vec::new(),
            rayleigh_to_eye,
        };
        sky.ms_heights.iter_mut().for_each(|h| *h *= sky.medium.top);
        sky.columns = sky.column_table();
        sky.ms = sky.ms_table();
        sky
    }

    fn top(&self) -> f64 {
        RADIUS + self.medium.top
    }

    fn lambdas(&self) -> usize {
        self.medium.wavelengths.len()
    }

    /// Densities at a height, interpolated.
    pub fn density(&self, height: f64) -> [f64; 3] {
        let x = (height.max(0.0) / PROFILE_STEP).min((self.profile.len() - 2) as f64);
        let i = x as usize;
        let f = x - i as f64;
        let (a, b) = (self.profile[i], self.profile[i + 1]);
        [a[0] + f * (b[0] - a[0]), a[1] + f * (b[1] - a[1]), a[2] + f * (b[2] - a[2])]
    }

    /// Columns from radius r at cosine mu to the top, integrated
    /// directly, by the midpoint rule.
    fn columns_direct(&self, r: f64, mu: f64, steps: usize) -> [f64; 3] {
        let length = to_sphere(r, mu, self.top()).unwrap_or(0.0).max(0.0);
        let dt = length / steps as f64;
        let mut c = [0.0; 3];
        for i in 0..steps {
            let t = (i as f64 + 0.5) * dt;
            let d = self.density((t * t + 2.0 * r * mu * t + r * r).sqrt() - RADIUS);
            for k in 0..3 {
                c[k] += d[k] * dt;
            }
        }
        c
    }

    fn column_table(&self) -> Vec<[f64; 3]> {
        let top = self.top();
        let h = (top * top - RADIUS * RADIUS).sqrt();
        let row = |j: usize| -> Vec<[f64; 3]> {
            let rho = h * j as f64 / (COLUMN_R - 1) as f64;
            let r = (rho * rho + RADIUS * RADIUS).sqrt();
            (0..COLUMN_MU)
                .map(|i| {
                    let x_mu = i as f64 / (COLUMN_MU - 1) as f64;
                    let (d_min, d_max) = (top - r, rho + h);
                    let d = d_min + x_mu * (d_max - d_min);
                    let mu = if d > 0.0 { ((h * h - rho * rho - d * d) / (2.0 * r * d)).clamp(-1.0, 1.0) } else { 1.0 };
                    self.columns_direct(r, mu, 500)
                })
                .collect()
        };
        parallel(COLUMN_R, row).into_iter().flatten().collect()
    }

    /// Columns from a height towards the top at cosine mu, or None where
    /// the ground is in the way.
    pub fn columns_to_top(&self, height: f64, mu: f64) -> Option<[f64; 3]> {
        let top = self.top();
        let r = RADIUS + height.clamp(0.0, self.medium.top);
        if to_ground(r, mu).is_some() {
            return None;
        }
        let h = (top * top - RADIUS * RADIUS).sqrt();
        let rho = (r * r - RADIUS * RADIUS).max(0.0).sqrt();
        let d = to_sphere(r, mu, top).unwrap_or(0.0).max(0.0);
        let (d_min, d_max) = (top - r, rho + h);
        let x = ((d - d_min) / (d_max - d_min)).clamp(0.0, 1.0) * (COLUMN_MU - 1) as f64;
        let y = (rho / h).clamp(0.0, 1.0) * (COLUMN_R - 1) as f64;
        let (i, j) = ((x as usize).min(COLUMN_MU - 2), (y as usize).min(COLUMN_R - 2));
        let (fx, fy) = (x - i as f64, y - j as f64);
        let at = |i: usize, j: usize| self.columns[j * COLUMN_MU + i];
        let mut c = [0.0; 3];
        for k in 0..3 {
            let low = at(i, j)[k] * (1.0 - fx) + at(i + 1, j)[k] * fx;
            let high = at(i, j + 1)[k] * (1.0 - fx) + at(i + 1, j + 1)[k] * fx;
            c[k] = low * (1.0 - fy) + high * fy;
        }
        Some(c)
    }

    /// The optical depth of columns, at each wavelength.
    fn depth(&self, c: [f64; 3]) -> Transfer {
        let m = &self.medium;
        (0..self.lambdas())
            .map(|l| m.rayleigh_scattering[l] * c[0] + m.mie_extinction[l] * c[1] + m.ozone_absorption[l] * c[2])
            .collect()
    }

    /// The sunlight that reaches a height from a sun at cosine mu_s from
    /// the zenith: the sun's transmittance, 0 below the horizon.
    pub fn sun_transmittance(&self, height: f64, mu_s: f64) -> Transfer {
        match self.columns_to_top(height, mu_s) {
            Some(c) => self.depth(c).iter().map(|d| (-d).exp()).collect(),
            None => vec![0.0; self.lambdas()],
        }
    }

    /// The path from radius `r` at cosine `mu` from the zenith, in
    /// `steps` growing as the square of their number, at the
    /// wavelengths `ls`, at most `most` m long.
    fn path(&self, r: f64, mu: f64, steps: usize, ls: &[usize], most: f64) -> Path {
        let m = &self.medium;
        let nk = ls.len();
        let ground = to_ground(r, mu);
        let length = ground.or_else(|| to_sphere(r, mu, self.top())).unwrap_or(0.0).min(most);
        let mut path = Path {
            length,
            ground: ground.is_some_and(|g| g <= most),
            at: Vec::with_capacity(steps),
            rayleigh: Vec::with_capacity(steps * nk),
            mie: Vec::with_capacity(steps * nk),
            through: Vec::with_capacity(steps * nk),
            transmittance: vec![1.0; nk],
        };
        for s in 0..steps {
            let t0 = length * (s as f64 / steps as f64).powi(2);
            let t1 = length * ((s + 1) as f64 / steps as f64).powi(2);
            let (t, dt) = ((t0 + t1) / 2.0, t1 - t0);
            let r_t = (t * t + 2.0 * r * mu * t + r * r).sqrt();
            let d = self.density(r_t - RADIUS);
            path.at.push((t, r_t));
            for (k, &l) in ls.iter().enumerate() {
                let rayleigh = m.rayleigh_scattering[l] * d[0];
                let extinction = rayleigh + m.mie_extinction[l] * d[1] + m.ozone_absorption[l] * d[2];
                let step = (-extinction * dt).exp();
                path.rayleigh.push(rayleigh);
                path.mie.push(m.mie_scattering[l] * d[1]);
                path.through.push(path.transmittance[k] * (1.0 - step) / extinction.max(1e-15));
                path.transmittance[k] *= step;
            }
        }
        path
    }

    /// The wavelengths, by index, Ψms is worked out at: all of them
    /// up to `MS_EVERY_UP_TO`, and beyond that every `MS_EVERY`th and
    /// the last, between which it is interpolated. Ψms is smooth in
    /// wavelength, and is most of the cost of the whole spectrum.
    fn ms_lambdas(&self) -> Vec<usize> {
        let nl = self.lambdas();
        if nl <= MS_EVERY_UP_TO {
            return (0..nl).collect();
        }
        let mut ls: Vec<usize> = (0..nl).step_by(MS_EVERY).collect();
        if *ls.last().unwrap() != nl - 1 {
            ls.push(nl - 1);
        }
        ls
    }

    fn ms_table(&self) -> Vec<Vec<f64>> {
        let m = &self.medium;
        let nl = self.lambdas();
        let ls = self.ms_lambdas();
        // As the renderer, 8 by 8 directions over the sphere; along
        // each, finer steps than its, growing as the square of their
        // number. A height's eight paths serve every sun there.
        let n = 8;
        let paths = parallel(MS_HEIGHTS * n, |i| {
            let mu = 1.0 - 2.0 * ((i % n) as f64 + 0.5) / n as f64;
            self.path(RADIUS + self.ms_heights[i / n].max(1.0), mu, 64, &ls, f64::INFINITY)
        });
        let row = |row: usize| -> Vec<f64> {
            let height = self.ms_heights[row / MS_MUS];
            let i = row % MS_MUS;
            let r = RADIUS + height.max(1.0);
            let c = -1.0 + 2.0 * i as f64 / (MS_MUS - 1) as f64;
            let mu_s = c * c.abs();
            let sin_s = (1.0 - mu_s * mu_s).max(0.0).sqrt();
            let nk = ls.len();
            let mut light = vec![0.0; nk];
            let mut fraction = vec![0.0; nk];
            for a in 0..n {
                let mu = 1.0 - 2.0 * (a as f64 + 0.5) / n as f64;
                let sin_v = (1.0 - mu * mu).max(0.0).sqrt();
                let path = &paths[row / MS_MUS * n + a];
                for b in 0..n {
                    let phi = 2.0 * PI * (b as f64 + 0.5) / n as f64;
                    let nu = sin_v * phi.cos() * sin_s + mu * mu_s;
                    for (s, &(t, r_t)) in path.at.iter().enumerate() {
                        let mu_t = (r * mu_s + t * nu) / r_t;
                        let sun = self.columns_to_top(r_t - RADIUS, mu_t);
                        for (k, &l) in ls.iter().enumerate() {
                            let scattering = path.rayleigh[s * nk + k] + path.mie[s * nk + k];
                            let through = path.through[s * nk + k];
                            let ts = sun.map_or(0.0, |c| {
                                (-(m.rayleigh_scattering[l] * c[0] + m.mie_extinction[l] * c[1] + m.ozone_absorption[l] * c[2]))
                                    .exp()
                            });
                            light[k] += ts * scattering / (4.0 * PI) * through;
                            fraction[k] += scattering * through;
                        }
                    }
                    if path.ground {
                        let mu_g = (r * mu_s + path.length * nu) / RADIUS;
                        let sun = self.sun_transmittance(0.0, mu_g);
                        for (k, &l) in ls.iter().enumerate() {
                            light[k] += path.transmittance[k] * sun[l] * mu_g.max(0.0) * GROUND_ALBEDO / PI;
                        }
                    }
                }
            }
            let count = (n * n) as f64;
            let psi: Vec<f64> = (0..nk).map(|k| light[k] / count / (1.0 - fraction[k] / count)).collect();
            // Between the wavelengths worked out, linearly.
            let w = &m.wavelengths;
            (0..nl)
                .map(|l| {
                    let k = ls.partition_point(|&x| x <= l).clamp(1, nk.max(2) - 1).min(nk - 1);
                    if nk == 1 || ls[k - 1] == l {
                        return psi[if nk == 1 { 0 } else { k - 1 }];
                    }
                    let (a, b) = (ls[k - 1], ls[k]);
                    let f = (w[l] - w[a]) / (w[b] - w[a]);
                    psi[k - 1] + f * (psi[k] - psi[k - 1])
                })
                .collect()
        };
        parallel(MS_HEIGHTS * MS_MUS, row)
    }

    /// Ψms at a height and sun cosine, interpolated.
    fn multiple(&self, height: f64, mu_s: f64, out: &mut [f64]) {
        let h = height.clamp(0.0, self.medium.top);
        let j = self.ms_heights.partition_point(|&x| x <= h).clamp(1, MS_HEIGHTS - 1) - 1;
        let fy = ((h - self.ms_heights[j]) / (self.ms_heights[j + 1] - self.ms_heights[j])).clamp(0.0, 1.0);
        let m = mu_s.clamp(-1.0, 1.0);
        let x = (m.signum() * m.abs().sqrt() + 1.0) / 2.0 * (MS_MUS - 1) as f64;
        let i = (x as usize).min(MS_MUS - 2);
        let fx = x - i as f64;
        let at = |i: usize, j: usize| &self.ms[j * MS_MUS + i];
        let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
        for l in 0..out.len() {
            out[l] = (a[l] * (1.0 - fx) + b[l] * fx) * (1.0 - fy) + (c[l] * (1.0 - fx) + d[l] * fx) * fy;
        }
    }

    /// What the air sends towards a point `height` above sea level from
    /// the direction at cosine `mu` from its zenith, for a sun at cosine
    /// `mu_s` from the zenith and `nu` from that direction: radiance per
    /// unit of the sun's irradiance outside the atmosphere, per
    /// steradian, and the transmittance along the line of sight. Light
    /// from the ground at the end of a line of sight that meets it is
    /// not included.
    pub fn radiance(&self, height: f64, mu: f64, mu_s: f64, nu: f64) -> (Transfer, Transfer) {
        self.radiance_in(height, mu, mu_s, nu, STEPS)
    }

    /// The same, in `steps` growing as the square of their number: short
    /// near the eye, where the air is densest.
    pub fn radiance_in(&self, height: f64, mu: f64, mu_s: f64, nu: f64, steps: usize) -> (Transfer, Transfer) {
        let path = self.sight(height, mu, steps);
        (self.along(&path, RADIUS + height, mu_s, nu), path.transmittance)
    }

    /// The line of sight of `radiance_in` from `height` at cosine `mu`,
    /// at every wavelength: `along` gives its light for one sun.
    pub fn sight(&self, height: f64, mu: f64, steps: usize) -> Path {
        let all: Vec<usize> = (0..self.lambdas()).collect();
        self.path(RADIUS + height, mu, steps, &all, f64::INFINITY)
    }

    /// The first `length` metres of that line of sight, or all of it
    /// where it is shorter: the haze between the eye and a point.
    pub fn segment(&self, height: f64, mu: f64, length: f64, steps: usize) -> Path {
        let all: Vec<usize> = (0..self.lambdas()).collect();
        self.path(RADIUS + height, mu, steps, &all, length)
    }

    /// What the air along a path from radius `r` sends to its start.
    pub fn along(&self, path: &Path, r: f64, mu_s: f64, nu: f64) -> Transfer {
        self.along_of_disc(path, r, mu_s, nu, 0.0)
    }

    /// The same from a sun or moon of angular `radius`, rad, that the
    /// horizon cuts as it sets, as the renderer has it
    /// (atmosphere.wgsl, `above_horizon`).
    pub fn along_of_disc(&self, path: &Path, r: f64, mu_s: f64, nu: f64, radius: f64) -> Transfer {
        let m = &self.medium;
        let nl = self.lambdas();
        let (pr, pm) = (rayleigh_phase(nu), mie_phase(nu, m.mie_g));
        let mut light = vec![0.0; nl];
        let mut ms = vec![0.0; nl];
        for (s, &(t, r_t)) in path.at.iter().enumerate() {
            let h_t = r_t - RADIUS;
            let mu_t = (r * mu_s + t * nu) / r_t;
            let sin_h = RADIUS / r_t.max(RADIUS);
            let horizon = -(1.0 - sin_h * sin_h).sqrt();
            // The share of the disc in sight, and what is left of its
            // light at the horizon where its centre is below it.
            let x = if radius > 0.0 { ((mu_t - horizon) / (2.0 * sin_h * radius) + 0.5).clamp(0.0, 1.0) } else { 1.0 };
            let seen = x * x * (3.0 - 2.0 * x);
            let mu_seen = if radius > 0.0 && seen > 0.0 { mu_t.max(horizon + 1e-9) } else { mu_t };
            let sun = if seen > 0.0 { self.columns_to_top(h_t, mu_seen).map(|c| self.depth(c)) } else { None };
            self.multiple(h_t, mu_t, &mut ms);
            for l in 0..nl {
                let ts = sun.as_ref().map_or(0.0, |depth| seen * (-depth[l]).exp());
                let rayleigh = path.rayleigh[s * nl + l] * self.rayleigh_to_eye[l];
                let mie = path.mie[s * nl + l];
                light[l] += path.through[s * nl + l] * (rayleigh * (pr * ts + ms[l]) + mie * (pm * ts + ms[l]));
            }
        }
        light
    }

    /// The illuminance the sky sheds on level ground `height` above sea
    /// level, per unit of the sun's irradiance outside the atmosphere,
    /// the sun at cosine mu_s from the zenith: the hemisphere above,
    /// in `rings` by twice as many segments.
    pub fn irradiance(&self, height: f64, mu_s: f64, rings: usize) -> Transfer {
        let nl = self.lambdas();
        let segments = 2 * rings;
        let sin_s = (1.0 - mu_s * mu_s).max(0.0).sqrt();
        let (d_theta, d_phi) = (PI / 2.0 / rings as f64, 2.0 * PI / segments as f64);
        let mut e = vec![0.0; nl];
        let r = RADIUS + height;
        let all: Vec<usize> = (0..nl).collect();
        for i in 0..rings {
            let theta = (i as f64 + 0.5) * d_theta;
            let mu = theta.cos();
            let path = self.path(r, mu, STEPS, &all, f64::INFINITY);
            // The sky is symmetric about the sun's vertical: half a turn,
            // twice.
            for j in 0..segments / 2 {
                let phi = (j as f64 + 0.5) * d_phi;
                let nu = theta.sin() * phi.cos() * sin_s + mu * mu_s;
                let l = self.along(&path, r, mu_s, nu);
                let w = 2.0 * mu * theta.sin() * d_theta * d_phi;
                for k in 0..nl {
                    e[k] += l[k] * w;
                }
            }
        }
        e
    }
}
