use serde_json::Value;
use tiktools_js_protocol::Notification;
pub const EVENTS_CAPABILITY: &str = "tiktools:events";
pub(crate) struct EventsPush(pub crate::Host);
impl EventsPush {
    pub(super) fn push_one(&self, json: &Value) -> Result<(), String> {
        (self.0)(Notification::Emit(json.clone())).map(|_| ())
    }
    pub(super) fn push_many(&self, json: &Value) -> Result<usize, String> {
        (self.0)(Notification::EmitMany(json.clone()))?
            .as_u64()
            .map(|n| n as usize)
            .ok_or_else(|| "invalid emit count".into())
    }
}
