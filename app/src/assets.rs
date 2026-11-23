//! Data files the app needs at startup. Small text files are fetched from
//! the dev server with hot reload, so they can change without a rebuild,
//! and compiled in otherwise. Large binary ones are always fetched.

use wasm_bindgen::JsValue;

pub const AIRCRAFT: &str = "assets/aircraft/light_single.toml";
pub const SHADER_COMMON: &str = "render/shaders/common.wgsl";
pub const SHADER_WORLD: &str = "render/shaders/world.wgsl";
pub const SHADER_AIRCRAFT: &str = "render/shaders/aircraft.wgsl";
pub const GEOID: &str = "assets/geoid/egm2008.geoid";

async fn fetch(path: &str) -> Result<web_sys::Response, JsValue> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window().ok_or("no window")?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_str(&format!("/{path}")))
        .await?
        .dyn_into()?;
    if !response.ok() {
        return Err(format!("{path}: HTTP {}", response.status()).into());
    }
    Ok(response)
}

/// Fetches a binary data file. These are too large to compile in, so
/// they come over the network in every build.
pub async fn load_bytes(path: &str) -> Result<Vec<u8>, JsValue> {
    let buffer = wasm_bindgen_futures::JsFuture::from(fetch(path).await?.array_buffer()?).await?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

#[cfg(feature = "hot_reload")]
pub async fn load(path: &str) -> Result<String, JsValue> {
    wasm_bindgen_futures::JsFuture::from(fetch(path).await?.text()?)
        .await?
        .as_string()
        .ok_or_else(|| format!("{path}: not text").into())
}

#[cfg(not(feature = "hot_reload"))]
pub async fn load(path: &str) -> Result<String, JsValue> {
    match path {
        AIRCRAFT => Ok(include_str!("../../assets/aircraft/light_single.toml")),
        SHADER_COMMON => Ok(include_str!("../../render/shaders/common.wgsl")),
        SHADER_WORLD => Ok(include_str!("../../render/shaders/world.wgsl")),
        SHADER_AIRCRAFT => Ok(include_str!("../../render/shaders/aircraft.wgsl")),
        _ => Err(format!("{path}: unknown asset")),
    }
    .map(String::from)
    .map_err(JsValue::from)
}

pub async fn shaders() -> Result<render::Shaders, JsValue> {
    Ok(render::Shaders {
        common: load(SHADER_COMMON).await?,
        world: load(SHADER_WORLD).await?,
        aircraft: load(SHADER_AIRCRAFT).await?,
    })
}
