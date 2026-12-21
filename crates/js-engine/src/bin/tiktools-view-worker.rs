//! Restricted JavaScript view worker. The transport exchanges data, never DOM handles.
use rquickjs::{Context, Function, Runtime};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, BufRead, Read, Write};
use std::time::{Duration, Instant};

const MAX_FRAME: usize = 1024 * 1024;
const VERSION: u32 = 1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, tag = "type", rename_all = "camelCase")]
enum Command {
    Init { version: u32, source: String },
    Event { event: Value },
    Close,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Reply {
    Ready { version: u32 },
    View { value: Value },
    Error { message: String },
    Closed,
}

fn read_command(input: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    let n = input
        .take((MAX_FRAME + 1) as u64)
        .read_until(b'\n', &mut bytes)?;
    if n == 0 {
        return Ok(None);
    }
    if n > MAX_FRAME || bytes.last() != Some(&b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid frame length",
        ));
    }
    Ok(Some(bytes))
}

fn response(out: &mut impl Write, reply: Reply) -> io::Result<()> {
    let bytes = serde_json::to_vec(&reply)?;
    if bytes.len() >= MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "reply exceeds frame limit",
        ));
    }
    out.write_all(&bytes)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn serve(input: &mut impl BufRead, out: &mut impl Write) -> Result<(), String> {
    let runtime = Runtime::new().map_err(|e| e.to_string())?;
    runtime.set_memory_limit(64 * 1024 * 1024);
    runtime.set_max_stack_size(512 * 1024);
    let context = Context::full(&runtime).map_err(|e| e.to_string())?;
    let mut initialized = false;
    response(out, Reply::Ready { version: VERSION }).map_err(|e| e.to_string())?;
    while let Some(line) = read_command(input).map_err(|e| e.to_string())? {
        let command = serde_json::from_slice(&line).map_err(|_| "invalid view request")?;
        let started = Instant::now();
        runtime.set_interrupt_handler(Some(Box::new(move || {
            started.elapsed() >= Duration::from_millis(500)
        })));
        let result = match command {
            Command::Init { version: VERSION, source } if !initialized => context.with(|ctx| {
                let handle: Function = ctx.eval(source)?;
                ctx.globals().set("__tiktools_view_handler", handle)?;
                let render: Function = ctx.eval(
                    "(stringify => event => stringify(__tiktools_view_handler(event)))(JSON.stringify)",
                )?;
                ctx.globals().set("__tiktools_view_render", render)?;
                Ok(Reply::View { value: run(&ctx, &Value::Null)? })
            }),
            Command::Event { event } if initialized => context.with(|ctx| {
                Ok(Reply::View { value: run(&ctx, &event)? })
            }),
            Command::Close if initialized => {
                response(out, Reply::Closed).map_err(|e| e.to_string())?;
                return Ok(());
            }
            _ => return Err("unexpected command or unsupported view version".into()),
        };
        // This protocol is synchronous. Promises and detached jobs are not a
        // supported delivery mechanism until the host has an explicit pump.
        if runtime.is_job_pending() {
            return Err("asynchronous view jobs are not supported".into());
        }
        match result {
            Ok(reply) => {
                initialized = true;
                response(out, reply).map_err(|e| e.to_string())?;
            }
            Err::<Reply, rquickjs::Error>(_error) => {
                return Err("view script failed or exceeded its execution limit".into());
            }
        }
    }
    Ok(())
}

fn run(ctx: &rquickjs::Ctx<'_>, event: &Value) -> rquickjs::Result<Value> {
    let render: Function = ctx.globals().get("__tiktools_view_render")?;
    let input = ctx.json_parse(event.to_string())?;
    let rendered: String = render.call((input,))?;
    if rendered.len() >= MAX_FRAME {
        return Err(rquickjs::Error::new_from_js_message(
            "string",
            "view",
            "view exceeds frame limit",
        ));
    }
    serde_json::from_str(&rendered).map_err(|_| rquickjs::Error::new_from_js("JSON", "view"))
}

fn main() -> std::process::ExitCode {
    let mut out = io::stdout().lock();
    match serve(&mut io::stdin().lock(), &mut out) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(message) => {
            let _ = response(&mut out, Reply::Error { message });
            std::process::ExitCode::FAILURE
        }
    }
}
