//! Runs a compute shader in the pinned headless Chrome, for the tests
//! that hold a shader to the crate it draws for.

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;
use gallery::Server;
use serde_json::json;

/// No bindings but the input and the output.
pub const NO_BINDINGS: &str = "() => []";
/// The output as the words, or as the floats, that the shader wrote.
pub const WORDS: &str = "bytes => Array.from(new Uint32Array(bytes))";
pub const FLOATS: &str = "bytes => Array.from(new Float32Array(bytes))";

/// A run of the shader `code`: `main` reads the words `input` at binding 0
/// of group 0 and writes `output` words at binding 1.
pub struct Pass<'a> {
    pub code: &'a str,
    pub input: &'a [u32],
    pub output: usize,
    pub workgroups: usize,
    /// JavaScript: from the device, the entries of each bind group beside
    /// the input and the output.
    pub bindings: &'a str,
    /// JavaScript: from the bytes written, the numbers to give.
    pub gather: &'a str,
}

/// Chrome with the page `/render/wgsl/<file>` of the server that `SERVER`
/// names, and that server. Any page of it will do for a shader: WebGPU
/// wants a secure context, which localhost is.
pub fn page(file: &str) -> io::Result<(Server, Chrome)> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let mut chrome = Chrome::launch(320, 240)?;
    chrome.open(&format!("http://localhost:{}/render/wgsl/{file}", server.port))?;
    chrome.wait_for("document.readyState === 'complete' && !!navigator.gpu", Duration::from_secs(300))?;
    Ok((server, chrome))
}

/// The numbers `pass` gives. An f64 holds a word and a float exactly.
pub fn run(chrome: &mut Chrome, pass: &Pass) -> io::Result<Vec<f64>> {
    let shader = json!({"code": pass.code, "input": pass.input, "output": pass.output, "workgroups": pass.workgroups});
    let given = chrome.evaluate(&format!("(\n{}\n)({shader}, {}, {})", include_str!("compute.js"), pass.bindings, pass.gather))?;
    Ok(given.as_array().expect("an array").iter().map(|x| x.as_f64().expect("a number")).collect())
}
