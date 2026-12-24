use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tiktools_js_client::{FfiBackend, JsClient, Notification, Plugin, Request};

#[test]
fn real_library_roundtrip() {
    let path = std::env::var_os("JS_TEST_LIBRARY").expect("build js-ffi and set JS_TEST_LIBRARY");
    // SAFETY: the test driver supplies its own freshly built library.
    let ffi = Arc::new(unsafe { FfiBackend::load(std::path::Path::new(&path)) }.unwrap());
    let events = Arc::new(Mutex::new(vec![]));
    let seen = events.clone();
    let mut client = JsClient::with_backend(
        ffi.clone(),
        Arc::new(move |event| {
            match event {
                Notification::Emit(v) => seen.lock().unwrap().push(v),
                Notification::Cancelled => return Ok(json!(false)),
                Notification::Log(text) => seen.lock().unwrap().push(json!(text)),
                _ => {}
            }
            Ok(Value::Null)
        }),
    );
    assert!(client
        .request(Request::Validate {
            source: "return {".into()
        })
        .is_err());
    assert_eq!(
        client
            .request(Request::Evaluate {
                source: "log('ok');return data.n + inputs.v".into(),
                event: json!({"data":{"n":40}}),
                inputs: json!({"v":2})
            })
            .unwrap(),
        json!(42)
    );
    let mut cancelled = JsClient::with_backend(ffi, Arc::new(|_| Ok(json!(true))));
    assert!(cancelled
        .request(Request::Scoped {
            source: "return 1".into(),
            event: Value::Null
        })
        .unwrap_err()
        .contains("cancel"));
    assert_eq!(
        client
            .request(Request::Scoped {
                source: "return {ok:true}".into(),
                event: Value::Null
            })
            .unwrap(),
        json!({"ok":true})
    );
    let dir = tempfile::tempdir().unwrap();
    // APFS rejects invalid UTF-8 filenames; Linux is the supported fixture
    // platform for byte-oriented plugin directories.
    #[cfg(target_os = "linux")]
    let plugin_dir = {
        use std::os::unix::ffi::OsStrExt;
        let mut bytes = dir.path().as_os_str().as_bytes().to_vec();
        bytes.extend_from_slice(b"/plugin-\xff");
        let path = std::path::PathBuf::from(std::ffi::OsStr::from_bytes(&bytes));
        std::fs::create_dir(&path).unwrap();
        path
    };
    #[cfg(not(target_os = "linux"))]
    let plugin_dir = dir.path().to_owned();
    std::fs::write(plugin_dir.join("dep.js"), "export const value = 0;").unwrap();
    std::fs::write(
        plugin_dir.join("index.js"),
        r#"import {emit} from "tiktools:events";
import {value} from "./dep.js";
 let n=0;
 export default { async call(){ emit({type:'test'}); return ++n + value; } };"#,
    )
    .unwrap();
    client
        .request(Request::Create(Plugin {
            name: "demo".into(),
            version: "1.0.0".into(),
            directory: plugin_dir,
            entry: "index.js".into(),
            aliases: Default::default(),
            events: true,
        }))
        .unwrap();
    for i in 1..=2 {
        assert_eq!(
            client
                .request(Request::Call {
                    request: json!({}),
                    context: json!({})
                })
                .unwrap(),
            json!(i)
        );
        client.request(Request::Pump).unwrap();
    }
    client.request(Request::Destroy).unwrap();
    assert!(client.request(Request::Pump).is_err());
    assert_eq!(
        *events.lock().unwrap(),
        vec![json!("ok"), json!({"type":"test"}), json!({"type":"test"})]
    );
}
