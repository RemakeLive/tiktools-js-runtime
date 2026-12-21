use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const DEADLINE: Duration = Duration::from_secs(10);

struct Worker {
    child: Arc<Mutex<Child>>,
    input: Option<ChildStdin>,
    watchdog: Option<(mpsc::Sender<()>, JoinHandle<()>)>,
    output: BufReader<ChildStdout>,
}

impl Worker {
    fn new() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tiktools-view-worker"))
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        // Bound pipe reads/writes as well as process shutdown without a
        // platform-specific timeout command. Killing the worker closes its pipes.
        let child = Arc::new(Mutex::new(child));
        let watched_child = Arc::clone(&child);
        let (stop, deadline) = mpsc::channel();
        let watchdog = thread::spawn(move || {
            if deadline.recv_timeout(DEADLINE).is_err() {
                let _ = watched_child.lock().unwrap().kill();
            }
        });
        let mut worker = Self {
            child,
            input: Some(input),
            watchdog: Some((stop, watchdog)),
            output,
        };
        assert_eq!(worker.read(), json!({"type":"ready","version":1}));
        worker
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        assert_ne!(
            self.output.read_line(&mut line).unwrap(),
            0,
            "worker exited or timed out before sending a reply",
        );
        serde_json::from_str(&line).unwrap()
    }

    fn call(&mut self, request: Value) -> Value {
        self.call_raw(&request.to_string())
    }

    fn call_raw(&mut self, request: &str) -> Value {
        writeln!(self.input.as_mut().unwrap(), "{request}").unwrap();
        self.read()
    }

    fn wait(&mut self) -> ExitStatus {
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(status) = self.child.lock().unwrap().try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "worker did not exit");
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Some((stop, watchdog)) = self.watchdog.take() {
            let _ = stop.send(());
            let _ = watchdog.join();
        }
        let mut child = self.child.lock().unwrap();
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[test]
fn state_stays_in_its_own_worker() {
    let start = json!({"type":"init","version":1,
        "source":"(() => { let count = 0; return event => ({ count: count += event?.step ?? 0, dom: typeof document, fetch: typeof fetch }); })()"});
    let event = json!({"type":"event","event":{"step":2}});
    let mut first = Worker::new();
    let mut second = Worker::new();
    let initial = json!({"type":"view","value":{"count":0,"dom":"undefined","fetch":"undefined"}});
    assert_eq!(first.call(start.clone()), initial);
    assert_eq!(second.call(start), initial);
    assert_eq!(first.call(event.clone())["value"]["count"], 2);
    assert_eq!(first.call(event.clone())["value"]["count"], 4);
    assert_eq!(second.call(event)["value"]["count"], 2);
    assert_eq!(
        first.call(json!({"type":"close"})),
        json!({"type":"closed"})
    );
    assert!(first.wait().success());
}

#[test]
fn rejects_unsupported_protocol_and_out_of_order_events() {
    for request in [
        json!({"type":"init","version":2,"source":"() => null"}),
        json!({"type":"event","event":null}),
    ] {
        let mut worker = Worker::new();
        assert_eq!(worker.call(request)["type"], "error");
        assert_eq!(worker.wait().code(), Some(1));
    }
}

#[test]
fn rejects_oversized_input_and_limits_runtime() {
    let mut worker = Worker::new();
    assert_eq!(
        worker.call(json!({"type":"init","version":1,"source":"x".repeat(1024 * 1024)}))["type"],
        "error"
    );
    assert_eq!(worker.wait().code(), Some(1));
    let mut worker = Worker::new();
    assert_eq!(
        worker.call(json!({"type":"init","version":1,"source":"() => { while (true) {} }"}))
            ["type"],
        "error"
    );
    assert_eq!(worker.wait().code(), Some(1));
}

#[test]
fn shuts_down_cleanly_on_close_or_input_eof() {
    for close in [true, false] {
        let mut worker = Worker::new();
        assert_eq!(
            worker.call(json!({"type":"init","version":1,"source":"() => null"})),
            json!({"type":"view","value":null}),
        );
        if close {
            assert_eq!(
                worker.call(json!({"type":"close"})),
                json!({"type":"closed"})
            );
        } else {
            drop(worker.input.take());
        }
        assert!(worker.wait().success());
        assert_eq!(worker.output.read_line(&mut String::new()).unwrap(), 0);
    }
}

#[test]
fn rejects_malformed_json_and_invalid_command_envelopes() {
    for request in ["{", r#"{"type":"init","version":1}"#] {
        let mut worker = Worker::new();
        assert_eq!(
            worker.call_raw(request),
            json!({"type":"error","message":"invalid view request"}),
        );
        assert_eq!(worker.wait().code(), Some(1));
    }
}
