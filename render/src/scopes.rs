//! Error scopes and uncaught errors, as the browser says them.
//!
//! wgpu 30 turns a browser's error into its own with `Error::from_js`
//! (backend/webgpu.rs), which knows `GPUValidationError` and
//! `GPUOutOfMemoryError` and panics on anything else: a
//! `GPUInternalError`, which a browser gives when its own compiler or
//! driver fails on what it was given, stopped the page with "Unexpected
//! error" in Firefox on a Mac (2026-12-05). In a browser the scopes are
//! pushed and popped here, on the `GPUDevice` itself, and what they
//! catch read from it; wgpu's own are not used. On a native device they
//! are wgpu's, which has no such fault.

use std::future::Future;
use std::pin::Pin;

/// What kind of error a browser gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Validation,
    Internal,
    OutOfMemory,
}

/// An error caught: its kind and what the browser said of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Caught {
    pub kind: Kind,
    pub message: String,
}

impl std::fmt::Display for Caught {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self.kind {
            Kind::Validation => "validation error",
            Kind::Internal => "internal error",
            Kind::OutOfMemory => "out of memory",
        };
        write!(f, "{kind}: {}", self.message)
    }
}

/// The first error caught, or None.
pub type Popped = Pin<Box<dyn Future<Output = Option<Caught>>>>;

/// Three scopes, one of each kind, pushed on `device`: what is done
/// until they are popped (`Scopes::pop`) is caught by them.
pub struct Scopes(imp::Scopes);

pub fn push(device: &wgpu::Device) -> Scopes {
    Scopes(imp::push(device, None))
}

/// The same, but what the internal scope catches is said to be an
/// internal error of the browser's with `message`, whatever it caught:
/// for a test that a pipeline the browser fails on is said, not a panic
/// (`break-shader=<draw>:internal`). The browser's own scopes are pushed
/// and popped as ever.
pub fn push_failing(device: &wgpu::Device, message: &str) -> Scopes {
    Scopes(imp::push(device, Some(message.to_string())))
}

impl Scopes {
    /// Pops the three, the last pushed first: the first error of out of
    /// memory, internal and validation, in that order.
    pub fn pop(self) -> Popped {
        imp::pop(self.0)
    }
}

/// Calls `handler` with every error no scope catches.
pub fn on_uncaptured(device: &wgpu::Device, handler: impl Fn(Caught) + Send + Sync + 'static) {
    imp::on_uncaptured(device, handler)
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::{Caught, Kind, Popped};
    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::*;

    pub struct Scopes {
        device: Option<JsValue>,
        wgpu: Option<[wgpu::ErrorScopeGuard; 3]>,
        failing: Option<String>,
    }

    /// The scopes' filters, as pushed.
    const FILTERS: [(&str, Kind); 3] = [("validation", Kind::Validation), ("internal", Kind::Internal), ("out-of-memory", Kind::OutOfMemory)];

    fn call(device: &JsValue, name: &str, argument: Option<&JsValue>) -> Option<JsValue> {
        let function = js_sys::Reflect::get(device, &JsValue::from_str(name)).ok()?.dyn_into::<js_sys::Function>().ok()?;
        match argument {
            Some(argument) => function.call1(device, argument).ok(),
            None => function.call0(device).ok(),
        }
    }

    pub fn push(device: &wgpu::Device, failing: Option<String>) -> Scopes {
        let Some(js) = device.as_webgpu().map(|d| JsValue::from(d.clone())) else {
            let wgpu = [wgpu::ErrorFilter::Validation, wgpu::ErrorFilter::Internal, wgpu::ErrorFilter::OutOfMemory].map(|filter| device.push_error_scope(filter));
            return Scopes { device: None, wgpu: Some(wgpu), failing };
        };
        for (filter, _) in FILTERS {
            call(&js, "pushErrorScope", Some(&JsValue::from_str(filter)));
        }
        Scopes { device: Some(js), wgpu: None, failing }
    }

    /// What a browser's error object says.
    fn message(error: &JsValue) -> String {
        js_sys::Reflect::get(error, &JsValue::from_str("message")).ok().and_then(|m| m.as_string()).unwrap_or_else(|| format!("{error:?}"))
    }

    pub fn pop(scopes: Scopes) -> Popped {
        let Scopes { device, wgpu, failing } = scopes;
        if let Some([validation, internal, memory]) = wgpu {
            let popped = [(memory.pop(), Kind::OutOfMemory), (internal.pop(), Kind::Internal), (validation.pop(), Kind::Validation)];
            return Box::pin(async move {
                for (future, kind) in popped {
                    if let Some(error) = future.await {
                        return Some(Caught { kind, message: error.to_string() });
                    }
                }
                None
            });
        }
        let device = device.expect("a browser's device");
        // The last pushed first.
        let promises: Vec<(Option<js_sys::Promise>, Kind)> = FILTERS.iter().rev().map(|&(_, kind)| (call(&device, "popErrorScope", None).map(js_sys::Promise::from), kind)).collect();
        Box::pin(async move {
            let mut first = None;
            for (promise, kind) in promises {
                let Some(promise) = promise else { continue };
                let caught = match wasm_bindgen_futures::JsFuture::from(promise).await {
                    Ok(error) if error.is_null() || error.is_undefined() => None,
                    Ok(error) => Some(Caught { kind, message: message(&error) }),
                    // A scope the browser would not pop: said, not lost.
                    Err(error) => Some(Caught { kind, message: format!("its error scope could not be popped: {}", message(&error)) }),
                };
                let caught = match (&failing, kind) {
                    (Some(message), Kind::Internal) => Some(Caught { kind, message: message.clone() }),
                    _ => caught,
                };
                first = first.or(caught);
            }
            first
        })
    }

    pub fn on_uncaptured(device: &wgpu::Device, handler: impl Fn(Caught) + Send + Sync + 'static) {
        let Some(js) = device.as_webgpu().map(|d| JsValue::from(d.clone())) else {
            device.on_uncaptured_error(std::sync::Arc::new(move |error| handler(super::of_wgpu(error))));
            return;
        };
        let listener = Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
            let error = js_sys::Reflect::get(&event, &JsValue::from_str("error")).unwrap_or(JsValue::NULL);
            let class = js_sys::Reflect::get(&error, &JsValue::from_str("constructor"))
                .and_then(|c| js_sys::Reflect::get(&c, &JsValue::from_str("name")))
                .ok()
                .and_then(|n| n.as_string())
                .unwrap_or_default();
            let kind = match class.as_str() {
                "GPUOutOfMemoryError" => Kind::OutOfMemory,
                "GPUInternalError" => Kind::Internal,
                _ => Kind::Validation,
            };
            handler(Caught { kind, message: message(&error) });
        });
        let _ = js_sys::Reflect::set(&js, &JsValue::from_str("onuncapturederror"), listener.as_ref());
        // The device holds it for as long as it lives.
        listener.forget();
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::{Caught, Kind, Popped};

    pub struct Scopes {
        wgpu: [wgpu::ErrorScopeGuard; 3],
        failing: Option<String>,
    }

    pub fn push(device: &wgpu::Device, failing: Option<String>) -> Scopes {
        Scopes { wgpu: [wgpu::ErrorFilter::Validation, wgpu::ErrorFilter::Internal, wgpu::ErrorFilter::OutOfMemory].map(|filter| device.push_error_scope(filter)), failing }
    }

    pub fn pop(scopes: Scopes) -> Popped {
        let [validation, internal, memory] = scopes.wgpu;
        let failing = scopes.failing;
        let popped = [(memory.pop(), Kind::OutOfMemory), (internal.pop(), Kind::Internal), (validation.pop(), Kind::Validation)];
        Box::pin(async move {
            let mut first = None;
            for (future, kind) in popped {
                let caught = future.await.map(super::of_wgpu);
                let caught = match (&failing, kind) {
                    (Some(message), Kind::Internal) => Some(Caught { kind, message: message.clone() }),
                    _ => caught,
                };
                first = first.or(caught);
            }
            first
        })
    }

    pub fn on_uncaptured(device: &wgpu::Device, handler: impl Fn(Caught) + Send + Sync + 'static) {
        device.on_uncaptured_error(std::sync::Arc::new(move |error| handler(super::of_wgpu(error))));
    }
}

/// wgpu's error, as caught here.
fn of_wgpu(error: wgpu::Error) -> Caught {
    let kind = match error {
        wgpu::Error::OutOfMemory { .. } => Kind::OutOfMemory,
        wgpu::Error::Internal { .. } => Kind::Internal,
        _ => Kind::Validation,
    };
    Caught { kind, message: error.to_string() }
}
