//! The loading screen's line for each step of the start: the page's
//! (`loading`) and a native program's (`native/loading.rs`).

/// The line for a step of the start as it begins, if it has one.
pub fn line(step: &str, detail: &str) -> Option<String> {
    Some(match step {
        "webgpu" => "looking for WebGPU".into(),
        "assets" => "loading data".into(),
        "renderer" => "starting the renderer".into(),
        "adapter" => "asking for the GPU".into(),
        "device" => "opening the GPU".into(),
        "ground" => "loading the ground".into(),
        "complete" | "settled" => "drawing".into(),
        _ if step.starts_with("pipeline ") => format!("compiling shaders, {detail}"),
        _ => return None,
    })
}
