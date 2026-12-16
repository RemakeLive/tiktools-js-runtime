#![cfg(feature = "embedded")]
use serde_json::{json, Value};
use std::sync::Arc;
use tiktools_js_client::{Host, JsClient, JsRuntime, Notification, Reply, Request};
struct TestTransport;
impl JsRuntime for TestTransport {
    fn request(&self, _: u64, request: &Request, host: &Host) -> Reply {
        match request {
            Request::Evaluate { event, .. } => Ok(event.clone()),
            Request::Scoped { .. } => host(Notification::Cancelled),
            _ => Err("unsupported request".into()),
        }
    }
}

#[test]
fn host_can_select_another_transport_once_without_changing_consumers() {
    JsClient::install_backend(Arc::new(TestTransport)).unwrap();
    let mut client = JsClient::new(Arc::new(|_| Ok(Value::Bool(true)))).unwrap();
    assert_eq!(
        client
            .request(Request::Evaluate {
                source: String::new(),
                event: json!(123),
                inputs: Value::Null
            })
            .unwrap(),
        json!(123)
    );
    assert_eq!(
        client
            .request(Request::Scoped {
                source: String::new(),
                event: Value::Null
            })
            .unwrap(),
        Value::Bool(true)
    );
    assert!(JsClient::install_backend(Arc::new(TestTransport)).is_err());
}
