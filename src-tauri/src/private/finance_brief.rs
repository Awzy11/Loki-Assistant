//! Public stand-in for the private money section of the daily brief. The finance code is not part of this
//! build; these entry points keep `daily_brief` and the brief route unchanged and add nothing to the brief.
use serde_json::Value;

pub fn text(_d: &Value) -> String {
    String::new()
}

pub fn speech(_d: &Value) -> String {
    String::new()
}

pub fn save(_date: &str, _text: &str, _speech: &str) {}

pub fn load_text(_date: &str) -> Option<String> {
    None
}

pub async fn money_section(_date: &str) -> Option<String> {
    None
}
