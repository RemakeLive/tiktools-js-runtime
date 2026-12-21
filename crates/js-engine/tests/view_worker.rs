use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct Worker {
    child: Child,
    input: ChildStdin,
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
        let mut worker = Self {
            child,
            input,
            output,
        };
        assert_eq!(worker.read(), json!({"type":"ready","version":1}));
        worker
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn call(&mut self, request: Value) -> Value {
        writeln!(self.input, "{request}").unwrap();
        self.read()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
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
    assert!(first.child.wait().unwrap().success());
}

#[test]
fn rejects_unsupported_protocol_and_out_of_order_events() {
    for request in [
        json!({"type":"init","version":2,"source":"() => null"}),
        json!({"type":"event","event":null}),
    ] {
        let mut worker = Worker::new();
        assert_eq!(worker.call(request)["type"], "error");
        assert!(!worker.child.wait().unwrap().success());
    }
}

#[test]
fn rejects_oversized_input_and_limits_runtime() {
    let mut worker = Worker::new();
    assert_eq!(
        worker.call(json!({"type":"init","version":1,"source":"x".repeat(1024 * 1024)}))["type"],
        "error"
    );
    assert!(!worker.child.wait().unwrap().success());
    let mut worker = Worker::new();
    assert_eq!(
        worker.call(json!({"type":"init","version":1,"source":"() => { while (true) {} }"}))
            ["type"],
        "error"
    );
    assert!(!worker.child.wait().unwrap().success());
}
