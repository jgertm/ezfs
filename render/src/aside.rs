//! Pipelines made aside: each asked of the browser with
//! `createRenderPipelineAsync`, which wgpu 30 does not call, so that it
//! is compiled while the page goes on and is said done on its own.
//!
//! WebGPU's `createRenderPipeline` returns at once, but the pipeline is
//! compiled before anything after it in the device's queue: in WebKit
//! (Source/WebGPU/WebGPU/RenderPipeline.mm, `Device::createRenderPipeline`
//! with `LibraryCompilation::Synchronous`) the GPU process translates its
//! WGSL to Metal and compiles that, a library a stage, one pipeline after
//! another on its WebGPU thread, and leaves the pipeline state's own
//! compile to the first draw with it; and the replies to the error
//! scopes the page waits on come only once all of that is done. An
//! iPhone sat on "compiling shaders, 1 of 66" for 70 s that way, and a
//! start that took longer looked stuck. `createRenderPipelineAsync`
//! compiles the libraries with Metal's asynchronous calls, several at
//! once, and the pipeline state with them (WebKit 321042@main,
//! "WebGPU async pipeline creation stalls rendering", 2026-09-14), and
//! answers each pipeline as it is done.
//!
//! wgpu builds the browser's descriptor itself and has no way to hand a
//! pipeline it did not make. So the descriptor is taken from wgpu as it
//! would call `createRenderPipeline` (a function of this page's own put
//! on the device for that one call), sent to `createRenderPipelineAsync`
//! instead, and what that gives is handed back to wgpu the same way,
//! from a `createRenderPipeline` of a pipeline that is never compiled.
//! On a native device a pipeline is made as before, there and then.

use std::future::Future;
use std::pin::Pin;

/// A pipeline being made: the browser's answer, or why it would not.
pub type Making = Pin<Box<dyn Future<Output = Result<wgpu::RenderPipeline, String>>>>;

/// Makes the pipelines `make` asks wgpu for, aside. `make` is called
/// once, now, and makes its shader modules there; what it returns is
/// given back with a future for each pipeline it asked for, in order.
pub fn aside<T>(device: &wgpu::Device, make: impl FnOnce() -> T) -> (T, Vec<Making>) {
    imp::aside(device, make)
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::Making;
    use std::cell::RefCell;
    use std::rc::Rc;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::*;

    const CREATE: &str = "createRenderPipeline";

    /// `device`'s `createRenderPipeline`, for as long as `during` runs,
    /// replaced by `instead`.
    fn replacing<T>(device: &JsValue, instead: &js_sys::Function, during: impl FnOnce() -> T) -> T {
        let name = JsValue::from_str(CREATE);
        js_sys::Reflect::set(device, &name, instead).expect("a device takes a property");
        let made = during();
        // The prototype's own again.
        js_sys::Reflect::delete_property(device.unchecked_ref::<js_sys::Object>(), &name).expect("a device lets go of a property");
        made
    }

    pub fn aside<T>(device: &wgpu::Device, make: impl FnOnce() -> T) -> (T, Vec<Making>) {
        let Some(js) = device.as_webgpu().map(|d| JsValue::from(d.clone())) else {
            // Not a browser's device: wgpu's own.
            return (make(), Vec::new());
        };
        // What wgpu would have asked the browser for, each pipeline's.
        let asked: Rc<RefCell<Vec<JsValue>>> = Rc::default();
        let record = {
            let asked = asked.clone();
            Closure::<dyn FnMut(JsValue) -> JsValue>::new(move |descriptor: JsValue| {
                asked.borrow_mut().push(descriptor);
                // Never drawn with: dropped as wgpu gives it.
                js_sys::Object::new().into()
            })
        };
        let made = replacing(&js, record.as_ref().unchecked_ref(), make);
        let asked = std::mem::take(&mut *asked.borrow_mut());
        // The module of the pipelines that carry the browser's back to
        // wgpu (`wrap`): one line, never compiled into anything.
        let carrier = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("carrier"),
            source: wgpu::ShaderSource::Wgsl("@vertex fn vs() -> @builtin(position) vec4f { return vec4f(0.0); }".into()),
        });
        let making = asked
            .into_iter()
            .map(|descriptor| {
                let promise = js_sys::Reflect::get(&js, &JsValue::from_str("createRenderPipelineAsync"))
                    .ok()
                    .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
                    .ok_or_else(|| "the browser has no createRenderPipelineAsync".to_string())
                    .and_then(|f| f.call1(&js, &descriptor).map_err(|e| message(&e)))
                    .map(|p| wasm_bindgen_futures::JsFuture::from(js_sys::Promise::from(p)));
                let (device, js, carrier) = (device.clone(), js.clone(), carrier.clone());
                Box::pin(async move {
                    let pipeline = promise?.await.map_err(|e| message(&e))?;
                    Ok(wrap(&device, &js, &carrier, pipeline))
                }) as Making
            })
            .collect();
        (made, making)
    }

    /// A `wgpu::RenderPipeline` of the browser's `pipeline`: wgpu asked
    /// for a pipeline of nothing, and given `pipeline`.
    fn wrap(device: &wgpu::Device, js: &JsValue, module: &wgpu::ShaderModule, pipeline: JsValue) -> wgpu::RenderPipeline {
        let given = Closure::<dyn FnMut(JsValue) -> JsValue>::new(move |_: JsValue| pipeline.clone());
        replacing(js, given.as_ref().unchecked_ref(), || {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: None,
                vertex: wgpu::VertexState { module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: None,
                multiview_mask: None,
                cache: None,
            })
        })
    }

    /// What a browser's error says: a `GPUPipelineError`'s message, or
    /// whatever else was thrown.
    fn message(error: &JsValue) -> String {
        let text = js_sys::Reflect::get(error, &JsValue::from_str("message"))
            .ok()
            .and_then(|m| m.as_string())
            .or_else(|| error.as_string())
            .unwrap_or_else(|| format!("{error:?}"));
        // A `GPUPipelineError`'s reason, "validation" or "internal".
        match js_sys::Reflect::get(error, &JsValue::from_str("reason")).ok().and_then(|r| r.as_string()) {
            Some(reason) => format!("{reason} error: {text}"),
            None => text,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::Making;

    pub fn aside<T>(_: &wgpu::Device, make: impl FnOnce() -> T) -> (T, Vec<Making>) {
        (make(), Vec::new())
    }
}

/// The time, ms: the page's clock in a browser.
pub fn clock() -> f64 {
    #[cfg(target_arch = "wasm32")]
    return js_sys::Date::now();
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::OnceLock;
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
    }
}

/// Ends after `ms` in a browser; never on a native device, where
/// nothing is made aside to wait for.
pub fn after(ms: f64) -> Pin<Box<dyn Future<Output = ()>>> {
    #[cfg(target_arch = "wasm32")]
    {
        let promise = js_sys::Promise::new(&mut |resolve, _| {
            let global = js_sys::global();
            let set = js_sys::Reflect::get(&global, &"setTimeout".into()).ok().and_then(|f| wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(f).ok());
            if let Some(set) = set {
                let _ = set.call2(&global, &resolve, &ms.into());
            }
        });
        Box::pin(async move {
            let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = ms;
        Box::pin(std::future::pending())
    }
}

/// The first of `futures` to end, and which, taken out; or None if
/// `timer` ends first, or there are none left.
pub async fn first<T>(futures: &mut [Option<Pin<Box<dyn Future<Output = T>>>>], timer: &mut Pin<Box<dyn Future<Output = ()>>>) -> Option<(usize, T)> {
    std::future::poll_fn(|context| {
        if futures.iter().all(Option::is_none) {
            return std::task::Poll::Ready(None);
        }
        for (n, slot) in futures.iter_mut().enumerate() {
            if let Some(future) = slot
                && let std::task::Poll::Ready(value) = future.as_mut().poll(context)
            {
                *slot = None;
                return std::task::Poll::Ready(Some((n, value)));
            }
        }
        timer.as_mut().poll(context).map(|()| None)
    })
    .await
}

/// A future run on its own (the page's executor in a browser), its
/// answer kept for whoever asks (`Spawned::take`): what the frames take
/// up as they are drawn, without waiting on it.
pub struct Spawned<T> {
    answer: std::rc::Rc<std::cell::RefCell<Option<T>>>,
    /// On a native device, polled as it is asked: what it waits on is
    /// answered at once there.
    future: Option<Pin<Box<dyn Future<Output = T>>>>,
}

pub fn spawn<T: 'static>(future: Pin<Box<dyn Future<Output = T>>>) -> Spawned<T> {
    let answer = std::rc::Rc::new(std::cell::RefCell::new(None));
    #[cfg(target_arch = "wasm32")]
    {
        let kept = answer.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let value = future.await;
            *kept.borrow_mut() = Some(value);
        });
        Spawned { answer, future: None }
    }
    #[cfg(not(target_arch = "wasm32"))]
    Spawned { answer, future: Some(future) }
}

impl<T> Spawned<T> {
    /// Its answer, once, when it has come.
    pub fn take(&mut self) -> Option<T> {
        if let Some(future) = self.future.as_mut() {
            let mut context = std::task::Context::from_waker(std::task::Waker::noop());
            if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
                self.future = None;
                return Some(value);
            }
        }
        self.answer.borrow_mut().take()
    }
}
