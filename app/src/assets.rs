//! Data files the app needs at startup. With hot reload they are fetched
//! from the dev server so they can change without a rebuild; otherwise
//! they are compiled in.

use wasm_bindgen::JsValue;

pub const AIRCRAFT: &str = "assets/aircraft/light_single.toml";
pub const SHADER_COMMON: &str = "render/shaders/common.wgsl";
pub const SHADER_WORLD: &str = "render/shaders/world.wgsl";
pub const SHADER_AIRCRAFT: &str = "render/shaders/aircraft.wgsl";

#[cfg(feature = "hot_reload")]
pub async fn load(path: &str) -> Result<String, JsValue> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window().ok_or("no window")?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_str(&format!("/{path}")))
        .await?
        .dyn_into()?;
    if !response.ok() {
        return Err(format!("{path}: HTTP {}", response.status()).into());
    }
    JsFuture::from(response.text()?)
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
