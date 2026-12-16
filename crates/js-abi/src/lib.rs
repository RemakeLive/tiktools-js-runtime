//! Both directions use the same synchronous, caller-owned response sink.
//! The sink and its context are borrowed only until the current call returns.
use std::{
    ffi::c_void,
    panic::{catch_unwind, AssertUnwindSafe},
};
use tiktools_js_protocol::{Reply, MAX_FRAME};
pub type Sink = unsafe extern "C" fn(*mut c_void, *const u8, usize) -> i32;
pub type Callback = unsafe extern "C" fn(u64, *const u8, usize, Sink, *mut c_void) -> i32;
pub type Dispatch = unsafe extern "C" fn(u64, *const u8, usize, Sink, *mut c_void, Callback) -> i32;

unsafe extern "C" fn receive(dst: *mut c_void, ptr: *const u8, len: usize) -> i32 {
    if dst.is_null() || ptr.is_null() || len > MAX_FRAME {
        return -1;
    }
    // SAFETY: the matching invoke owns the destination until this callback returns.
    let slot = unsafe { &mut *dst.cast::<Option<Reply>>() };
    if slot.is_some() {
        return -1;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    *slot = serde_json::from_slice(bytes).ok();
    if slot.is_some() {
        0
    } else {
        -1
    }
}

/// # Safety
/// The callee must use the provided sink synchronously and at most once, with valid bytes.
pub unsafe fn invoke<T: serde::Serialize>(
    value: &T,
    call: impl FnOnce(*const u8, usize, Sink, *mut c_void) -> i32,
) -> Reply {
    let data = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if data.len() > MAX_FRAME {
        return Err("JS frame exceeds limit".into());
    }
    let mut out: Option<Reply> = None;
    if call(
        data.as_ptr(),
        data.len(),
        receive,
        (&mut out as *mut Option<Reply>).cast(),
    ) != 0
    {
        return Err("JS transport failed".into());
    }
    out.ok_or("missing JS response")?
}

/// # Safety
/// Input must be readable for len bytes. The caller supplies a valid sink and context.
pub unsafe fn serve<T: serde::de::DeserializeOwned>(
    ptr: *const u8,
    len: usize,
    sink: Sink,
    ctx: *mut c_void,
    handle: impl FnOnce(T) -> Reply,
) -> i32 {
    if ptr.is_null() || len > MAX_FRAME {
        return -1;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
        let reply = serde_json::from_slice(bytes)
            .map_err(|_| "invalid JS frame".to_string())
            .and_then(handle);
        let Ok(data) = serde_json::to_vec(&reply) else {
            return -1;
        };
        if data.len() > MAX_FRAME {
            return -1;
        }
        unsafe { sink(ctx, data.as_ptr(), data.len()) }
    }))
    .unwrap_or(-1)
}
