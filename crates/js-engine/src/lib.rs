mod quickjs;
mod script;
use quickjs::{
    events::EventsPush,
    host::{HostConfig, QuickJsHost},
};
use serde_json::Value;
use std::{cell::RefCell, collections::HashMap, sync::Arc};
use tiktools_js_protocol::{Notification as N, Reply, Request};
pub type Host = Arc<dyn Fn(N) -> Reply + Send + Sync>;
thread_local! {static VMS:RefCell<HashMap<u64,QuickJsHost>>=RefCell::default();}
pub fn execute(id: u64, request: Request, host: Host) -> Reply {
    let service = script::ScriptService;
    match request {
        Request::Validate { source } => service.validate(&source).map(|_| Value::Null),
        Request::Evaluate {
            source,
            event,
            inputs,
        } => service.evaluate_with_host(&source, &event, &inputs, host),
        Request::Scoped { source, event } => service.evaluate_scoped(&source, &event, move || {
            !matches!(host(N::Cancelled), Ok(Value::Bool(false)))
        }),
        cmd => VMS.with(|vms| {
            let mut table = vms.try_borrow_mut().map_err(|_| "reentrant VM call")?;
            match cmd {
                Request::Create(p) => {
                    if table.contains_key(&id) {
                        return Err("duplicate VM".into());
                    }
                    let vm = QuickJsHost::load(HostConfig {
                        name: p.name,
                        version: p.version,
                        directory: p.directory,
                        entry: p.entry,
                        aliases: p.aliases,
                        events: p.events.then(|| Arc::new(EventsPush(host.clone()))),
                        messages: host.clone(),
                        wake: Arc::new(move || {
                            let _ = host(N::Wake);
                        }),
                    })?;
                    table.insert(id, vm);
                    Ok(Value::Null)
                }
                Request::Destroy => table
                    .remove(&id)
                    .ok_or("unknown VM")?
                    .unload()
                    .map(|_| Value::Null),
                Request::Call { request, context } => table
                    .get_mut(&id)
                    .ok_or("unknown VM")?
                    .call(&request, &context),
                Request::Pump => {
                    table.get_mut(&id).ok_or("unknown VM")?.pump();
                    Ok(Value::Null)
                }
                _ => unreachable!(),
            }
        }),
    }
}

// rquickjs 0.15 only exposes whole-queue draining. Step once to keep scoped
// job accounting, cancellation probes and the existing timer ordering.
fn step_job(ctx: &rquickjs::Ctx<'_>) -> bool {
    use rquickjs::qjs;
    let mut owner = std::ptr::null_mut();
    // SAFETY: Ctx holds the live runtime lock. QuickJS reports the context
    // owning a failed job. Take and free its pending exception exactly once
    // so it cannot leak into a later call, as in the 0.14 job loop.
    unsafe {
        let result =
            qjs::JS_ExecutePendingJob(qjs::JS_GetRuntime(ctx.as_raw().as_ptr()), &mut owner);
        if result < 0 && !owner.is_null() {
            qjs::JS_FreeValue(owner, qjs::JS_GetException(owner));
        }
        result != 0
    }
}
