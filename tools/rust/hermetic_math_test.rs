//! A program built with `defs.bzl` computes as the `libm` crate does,
//! bit for bit, whatever C library the machine has.

use std::process::Command;

fn expected(name: &str, x: f64) -> f64 {
    let y = x as f32;
    match name {
        "sin" => libm::sin(x),
        "cos" => libm::cos(x),
        "tan" => libm::tan(x),
        "atan" => libm::atan(x),
        "exp" => libm::exp(x),
        "exp2" => libm::exp2(x),
        "exp_m1" => libm::expm1(x),
        "sinh" => libm::sinh(x),
        "cosh" => libm::cosh(x),
        "tanh" => libm::tanh(x),
        "cbrt" => libm::cbrt(x),
        "asin" => libm::asin(x / 40.0),
        "acos" => libm::acos(x / 40.0),
        "ln" => libm::log(x.abs()),
        "log2" => libm::log2(x.abs()),
        "log10" => libm::log10(x.abs()),
        "ln_1p" => libm::log1p(x.abs()),
        "powf" => libm::pow(x.abs(), 1.37),
        "atan2" => libm::atan2(x, 1.3),
        "hypot" => libm::hypot(x, 1.3),
        "sinf" => libm::sinf(y) as f64,
        "cosf" => libm::cosf(y) as f64,
        "expf" => libm::expf(y / 4.0) as f64,
        "powf32" => libm::powf(y.abs(), 1.37) as f64,
        _ => panic!("unknown function {name}"),
    }
}

#[test]
fn probe_agrees_with_libm() {
    let probe = std::env::var("PROBE").expect("PROBE");
    let out = Command::new(&probe).output().expect("run the probe");
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let mut lines = 0;
    let mut wrong = vec![];
    for line in text.lines() {
        let mut words = line.split(' ');
        let (name, x, got) = (words.next().unwrap(), words.next().unwrap(), words.next().unwrap());
        let x = f64::from_bits(u64::from_str_radix(x, 16).unwrap());
        let got = u64::from_str_radix(got, 16).unwrap();
        let want = expected(name, x).to_bits();
        if got != want {
            wrong.push(format!("{name}({x:e}): {:e}, libm {:e}", f64::from_bits(got), f64::from_bits(want)));
        }
        lines += 1;
    }
    assert_eq!(lines, 4000 * 24);
    assert!(wrong.is_empty(), "{} of {lines} results differ from libm, the first: {:?}", wrong.len(), &wrong[..wrong.len().min(5)]);
}
