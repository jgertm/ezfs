//! The C maths functions that Rust and LLVM call, from the `libm` crate,
//! linked into every program: tools/rust/README.md.
//!
//! On Linux `f64::sin` and its kind call `sin` in the C library, and on
//! macOS in libSystem: the machine's, not the build's. The results of
//! one program differ in the last bit between glibc 2.39 and 2.44, and
//! a calculation near a limit can then fail on one machine only. A
//! program that defines `sin` itself calls its own: the linker prefers
//! a definition in an object to one in a shared library. WebAssembly
//! already uses `libm`, so the browser and the tools agree.

#![no_std]
#![allow(clippy::missing_safety_doc)]

macro_rules! unary {
    ($($name:ident: $t:ty;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: $t) -> $t {
            libm::$name(x)
        }
    )*};
}

macro_rules! binary {
    ($($name:ident: $t:ty;)*) => {$(
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(x: $t, y: $t) -> $t {
            libm::$name(x, y)
        }
    )*};
}

unary! {
    acos: f64; asin: f64; atan: f64; cbrt: f64; cos: f64; cosh: f64;
    erf: f64; erfc: f64; exp: f64; exp2: f64; exp10: f64; expm1: f64;
    lgamma: f64; log: f64; log10: f64; log1p: f64; log2: f64; sin: f64;
    sinh: f64; tan: f64; tanh: f64; tgamma: f64;
    acosf: f32; asinf: f32; atanf: f32; cbrtf: f32; cosf: f32; coshf: f32;
    erff: f32; erfcf: f32; expf: f32; exp2f: f32; exp10f: f32; expm1f: f32;
    lgammaf: f32; logf: f32; log10f: f32; log1pf: f32; log2f: f32; sinf: f32;
    sinhf: f32; tanf: f32; tanhf: f32; tgammaf: f32;
}

binary! {
    atan2: f64; hypot: f64; pow: f64;
    atan2f: f32; hypotf: f32; powf: f32;
}

#[unsafe(no_mangle)]
pub extern "C" fn fma(x: f64, y: f64, z: f64) -> f64 {
    libm::fma(x, y, z)
}

#[unsafe(no_mangle)]
pub extern "C" fn fmaf(x: f32, y: f32, z: f32) -> f32 {
    libm::fmaf(x, y, z)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sincos(x: f64, s: *mut f64, c: *mut f64) {
    let (sin, cos) = libm::sincos(x);
    unsafe {
        *s = sin;
        *c = cos;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sincosf(x: f32, s: *mut f32, c: *mut f32) {
    let (sin, cos) = libm::sincosf(x);
    unsafe {
        *s = sin;
        *c = cos;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn lgamma_r(x: f64, sign: *mut i32) -> f64 {
    let (y, s) = libm::lgamma_r(x);
    unsafe { *sign = s };
    y
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn lgammaf_r(x: f32, sign: *mut i32) -> f32 {
    let (y, s) = libm::lgammaf_r(x);
    unsafe { *sign = s };
    y
}
