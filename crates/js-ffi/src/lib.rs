use std::{ffi::c_void, sync::Arc};
use tiktools_js_abi::{invoke, serve, Callback, Sink};
#[no_mangle]
pub extern "C" fn tiktools_js_abi() -> u32 {
    tiktools_js_protocol::ABI
}

/// # Safety
/// The request and response sink must remain valid during this call.
/// The host callback must remain callable for the lifetime of the process.
#[no_mangle]
pub unsafe extern "C" fn tiktools_js_dispatch_v1(
    id: u64,
    ptr: *const u8,
    len: usize,
    sink: Sink,
    ctx: *mut c_void,
    callback: Callback,
) -> i32 {
    let host: tiktools_js_engine::Host =
        Arc::new(move |event: tiktools_js_protocol::Notification| unsafe {
            invoke(&event, |p, n, s, c| callback(id, p, n, s, c))
        });
    unsafe {
        serve(ptr, len, sink, ctx, |request| {
            tiktools_js_engine::execute(id, request, host)
        })
    }
}
