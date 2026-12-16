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
