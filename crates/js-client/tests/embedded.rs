#![cfg(feature = "embedded")]
use serde_json::{json, Value};
use std::sync::Arc;
use tiktools_js_client::{JsClient, Notification, Plugin, Request};

#[test]
fn pinned_image_runs_both_consumers() {
    let mut vm = JsClient::new(Arc::new(|event| match event {
        Notification::Cancelled => Ok(Value::Bool(false)),
        _ => Err("unexpected host request".into()),
    }))
    .unwrap();
    let result = vm
        .request(Request::Scoped {
            source: "return {value: data.n + 2};".into(),
            event: json!({"data":{"n":40}}),
        })
        .unwrap();
    assert_eq!(result["value"], 42);
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("main.js"),
        "export default {call: () => ({ok:true})};",
    )
    .unwrap();
    vm.request(Request::Create(Plugin {
        name: "demo".into(),
        version: "1.0.0".into(),
        directory: root.path().into(),
        entry: "main.js".into(),
        aliases: Default::default(),
        events: false,
    }))
    .unwrap();
    assert_eq!(
        vm.request(Request::Call {
            request: json!({}),
            context: json!({})
        })
        .unwrap(),
        json!({"ok":true})
    );
    vm.request(Request::Destroy).unwrap();
}

#[test]
#[cfg(windows)]
fn repairs_a_truncated_dll_before_loading() {
    let root = tempfile::tempdir().unwrap();
    let dir = root
        .path()
        .join("TikTools")
        .join("js-runtime")
        .join(env!("TIKTOOLS_JS_DIGEST"));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tiktools_js.dll");
    std::fs::write(&path, b"truncated").unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "pinned_image_runs_both_consumers"])
        .env("LOCALAPPDATA", root.path())
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(
        std::fs::read(path).unwrap(),
        include_bytes!(concat!(env!("OUT_DIR"), "/runtime.bin")).as_slice()
    );
}
