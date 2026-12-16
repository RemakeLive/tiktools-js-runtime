//! One transport endpoint per evaluator or plugin, driven by its owner thread.
use libloading::Library;
use std::{
    collections::HashMap,
    ffi::c_void,
    marker::PhantomData,
    path::Path,
    rc::Rc,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, LazyLock, Mutex,
    },
};
use tiktools_js_abi::{Dispatch, Sink};
pub use tiktools_js_protocol::{Notification, Plugin, Reply, Request, SCOPED_SCRIPT_LIMITS};
pub type Host = Arc<dyn Fn(Notification) -> Reply + Send + Sync>;

pub trait JsRuntime: Send + Sync {
    fn request(&self, id: u64, request: &Request, host: &Host) -> Reply;
}

pub struct FfiBackend {
    dispatch: Dispatch,
}
static HOSTS: LazyLock<Mutex<HashMap<u64, Host>>> = LazyLock::new(Default::default);

unsafe extern "C" fn notify(
    id: u64,
    ptr: *const u8,
    len: usize,
    sink: Sink,
    ctx: *mut c_void,
) -> i32 {
    // SAFETY: the loaded ABI supplies borrowed input and a synchronous response sink.
    unsafe {
        tiktools_js_abi::serve(ptr, len, sink, ctx, |event| {
            let host = HOSTS
                .lock()
                .unwrap()
                .get(&id)
                .cloned()
                .ok_or("JS instance closed")?;
            host(event)
        })
    }
}

impl FfiBackend {
    /// # Safety
    /// The file must be a trusted, verified runtime implementing the v1 ABI.
    pub unsafe fn load(path: &Path) -> Result<Self, String> {
        let lib = unsafe { Library::new(path) }.map_err(|e| e.to_string())?;
        let version = unsafe { lib.get::<unsafe extern "C" fn() -> u32>(b"tiktools_js_abi\0") }
            .map_err(|e| e.to_string())?;
        if unsafe { version() } != tiktools_js_protocol::ABI {
            return Err("incompatible JS runtime ABI".into());
        }
        let dispatch = *unsafe { lib.get::<Dispatch>(b"tiktools_js_dispatch_v1\0") }
            .map_err(|e| e.to_string())?;
        // Node addons and TLS destructors can still run after a plugin exits.
        std::mem::forget(lib);
        Ok(Self { dispatch })
    }
}
impl JsRuntime for FfiBackend {
    fn request(&self, id: u64, request: &Request, _host: &Host) -> Reply {
        // SAFETY: the pinned v1 library completes the sink synchronously.
        unsafe {
            tiktools_js_abi::invoke(request, |p, n, s, c| {
                (self.dispatch)(id, p, n, s, c, notify)
            })
        }
    }
}

pub struct JsClient {
    backend: Arc<dyn JsRuntime>,
    host: Host,
    id: u64,
    active: bool,
    owner: PhantomData<Rc<()>>,
}
impl JsClient {
    pub fn with_backend(backend: Arc<dyn JsRuntime>, host: Host) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .expect("JS handle space exhausted");
        HOSTS.lock().unwrap().insert(id, host.clone());
        Self {
            backend,
            host,
            id,
            active: false,
            owner: PhantomData,
        }
    }
    pub fn request(&mut self, request: Request) -> Reply {
        let result = self.backend.request(self.id, &request, &self.host);
        match request {
            Request::Create(_) if result.is_ok() => self.active = true,
            Request::Destroy => self.active = false,
            _ => {}
        }
        result
    }
}
impl Drop for JsClient {
    fn drop(&mut self) {
        if self.active {
            let _ = self.request(Request::Destroy);
        }
        HOSTS.lock().unwrap().remove(&self.id);
    }
}

#[cfg(feature = "embedded")]
static BACKEND: Mutex<Option<Arc<dyn JsRuntime>>> = Mutex::new(None);

#[cfg(feature = "embedded")]
impl JsClient {
    /// Select the transport once at host startup. All subsequent plugin and
    /// script clients share it. Existing instances cannot be hot-swapped.
    pub fn install_backend(backend: Arc<dyn JsRuntime>) -> Result<(), String> {
        let mut slot = BACKEND.lock().map_err(|_| "JS initialization failed")?;
        if slot.is_some() {
            return Err("JS backend already initialized".into());
        }
        *slot = Some(backend);
        Ok(())
    }

    pub fn new(host: Host) -> Result<Self, String> {
        let mut slot = BACKEND.lock().map_err(|_| "JS initialization failed")?;
        let backend = match slot.as_ref() {
            Some(value) => value.clone(),
            None => {
                let value: Arc<dyn JsRuntime> = Arc::new(embedded::load()?);
                *slot = Some(value.clone());
                value
            }
        };
        drop(slot);
        Ok(Self::with_backend(backend, host))
    }
}

#[cfg(feature = "embedded")]
mod embedded;
