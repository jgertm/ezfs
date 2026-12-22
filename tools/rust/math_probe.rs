//! Prints each maths method's result over a sweep of inputs, a line
//! each: the function, the input bits and the result bits, in hex.

use std::hint::black_box;

/// The inputs: a sweep over [-40, 40), and over (0, 80] for the
/// functions defined only there.
pub fn inputs() -> impl Iterator<Item = f64> {
    (0..4000).map(|i| -40.0 + i as f64 * 0.02 + 0.001_234_5)
}

fn main() {
    let unary: [(&str, fn(f64) -> f64); 18] = [
        ("sin", f64::sin),
        ("cos", f64::cos),
        ("tan", f64::tan),
        ("atan", f64::atan),
        ("exp", f64::exp),
        ("exp2", f64::exp2),
        ("exp_m1", f64::exp_m1),
        ("sinh", f64::sinh),
        ("cosh", f64::cosh),
        ("tanh", f64::tanh),
        ("cbrt", f64::cbrt),
        ("asin", |x| (x / 40.0).asin()),
        ("acos", |x| (x / 40.0).acos()),
        ("ln", |x| x.abs().ln()),
        ("log2", |x| x.abs().log2()),
        ("log10", |x| x.abs().log10()),
        ("ln_1p", |x| x.abs().ln_1p()),
        ("powf", |x| x.abs().powf(1.37)),
    ];
    for x in inputs() {
        for (name, f) in &unary {
            println!("{name} {:016x} {:016x}", x.to_bits(), black_box(f)(black_box(x)).to_bits());
        }
        println!("atan2 {:016x} {:016x}", x.to_bits(), black_box(x).atan2(black_box(1.3)).to_bits());
        println!("hypot {:016x} {:016x}", x.to_bits(), black_box(x).hypot(black_box(1.3)).to_bits());
        let y = x as f32;
        println!("sinf {:016x} {:016x}", x.to_bits(), (black_box(y).sin() as f64).to_bits());
        println!("cosf {:016x} {:016x}", x.to_bits(), (black_box(y).cos() as f64).to_bits());
        println!("expf {:016x} {:016x}", x.to_bits(), ((black_box(y) / 4.0).exp() as f64).to_bits());
        println!("powf32 {:016x} {:016x}", x.to_bits(), (black_box(y).abs().powf(1.37) as f64).to_bits());
    }
}
