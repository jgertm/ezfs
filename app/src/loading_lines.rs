//! A native program's line for each step of the start
//! (`native/loading.rs`). The page says a word and fills its one bar
//! (`loading`).

/// The line for a step of the start as it begins, if it has one.
pub fn line(step: &str, detail: &str) -> Option<String> {
    Some(match step {
        "webgpu" => "looking for WebGPU".into(),
        "assets" => "loading data".into(),
        "recording" => "finding the recording".into(),
        "renderer" => "starting the renderer".into(),
        "adapter" => "asking for the GPU".into(),
        "device" => "opening the GPU".into(),
        "ground" => "loading the ground".into(),
        "complete" | "settled" => "drawing".into(),
        "pipelines" => format!("compiling {detail} shaders"),
        _ => return None,
    })
}
