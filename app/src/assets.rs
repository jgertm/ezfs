//! Data files the app needs at startup. Small text files are fetched from
//! the dev server with hot reload, so they can change without a rebuild,
//! and compiled in otherwise. Binary ones, the aircraft's model among
//! them, are always fetched.

use wasm_bindgen::JsValue;

pub const AIRCRAFT: &str = "assets/aircraft/c172sp/flight.toml";
pub const MODEL: &str = "assets/aircraft/c172sp/c172sp.glb";
pub const SHADER_COMMON: &str = "render/shaders/common.wgsl";
pub const SHADER_WORLD: &str = "render/shaders/world.wgsl";
pub const SHADER_TERRAIN: &str = "render/shaders/terrain.wgsl";
pub const SHADER_AIRCRAFT: &str = "render/shaders/aircraft.wgsl";
pub const SHADER_TONEMAP: &str = "render/shaders/tonemap.wgsl";
pub const GEOID: &str = "assets/geoid/egm2008.geoid";
pub const TERRAIN_INDEX: &str = "assets/terrain/terrain.json";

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

/// Fetches a text file that is never compiled in.
pub async fn load_text(path: &str) -> Result<String, JsValue> {
    wasm_bindgen_futures::JsFuture::from(fetch(path).await?.text()?)
        .await?
        .as_string()
        .ok_or_else(|| format!("{path}: not text").into())
}

#[cfg(feature = "hot_reload")]
pub async fn load(path: &str) -> Result<String, JsValue> {
    load_text(path).await
}

#[cfg(not(feature = "hot_reload"))]
pub async fn load(path: &str) -> Result<String, JsValue> {
    match path {
        AIRCRAFT => Ok(include_str!("../../assets/aircraft/c172sp/flight.toml")),
        SHADER_COMMON => Ok(include_str!("../../render/shaders/common.wgsl")),
        SHADER_WORLD => Ok(include_str!("../../render/shaders/world.wgsl")),
        SHADER_TERRAIN => Ok(include_str!("../../render/shaders/terrain.wgsl")),
        SHADER_AIRCRAFT => Ok(include_str!("../../render/shaders/aircraft.wgsl")),
        SHADER_TONEMAP => Ok(include_str!("../../render/shaders/tonemap.wgsl")),
        _ => Err(format!("{path}: unknown asset")),
    }
    .map(String::from)
    .map_err(JsValue::from)
}

pub async fn shaders() -> Result<render::Shaders, JsValue> {
    let (common, world, terrain, aircraft, tonemap) = futures_util::future::try_join5(
        load(SHADER_COMMON),
        load(SHADER_WORLD),
        load(SHADER_TERRAIN),
        load(SHADER_AIRCRAFT),
        load(SHADER_TONEMAP),
    )
    .await?;
    Ok(render::Shaders {
        common,
        world,
        terrain,
        aircraft,
        tonemap,
    })
}
