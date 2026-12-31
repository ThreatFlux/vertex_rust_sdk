//! Requests that name a field both with a typed setting and among the others.

use serde::{de::IgnoredAny, Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use std::fmt;
use threatflux_vertex_rust_sdk::claude::{MessageRequest, Metadata};
use threatflux_vertex_rust_sdk::models::GenerateContentRequest;
use threatflux_vertex_rust_sdk::types::{GenerationConfig, RequestMetadata, ToolCall};

/// The names of a JSON object in order, also those that it repeats.
struct Names(Vec<String>);

impl<'de> Deserialize<'de> for Names {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Names;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut names = Vec::new();
                while let Some((name, IgnoredAny)) = map.next_entry()? {
                    names.push(name);
                }
                Ok(Names(names))
            }
        }
        deserializer.deserialize_map(Visitor)
    }
}

fn written(value: &impl Serialize, name: &str) -> Value {
    let text = serde_json::to_string(value).unwrap();
    let names: Names = serde_json::from_str(&text).unwrap();
    assert_eq!(names.0.iter().filter(|other| *other == name).count(), 1, "{text}");
    serde_json::from_str::<Value>(&text).unwrap()[name].clone()
}

#[test]
fn an_extra_generation_option_replaces_the_typed_one() {
    let mut config = GenerationConfig::default().with_extra("maxOutputTokens", json!(100));
    config.temperature = Some(0.5);
    assert_eq!(written(&config, "maxOutputTokens"), 100);
    assert_eq!(written(&config, "temperature"), 0.5);

    let request = GenerateContentRequest::new("Hi").with_generation_config(config);
    let text = serde_json::to_string(&request).unwrap();
    assert_eq!(text.matches("maxOutputTokens").count(), 1, "{text}");
}

#[test]
fn an_extra_request_field_replaces_the_typed_one() {
    let request = GenerateContentRequest::new("Hi").with_extra("contents", json!([]));
    assert_eq!(written(&request, "contents"), json!([]));

    let request = MessageRequest::new().max_tokens(10).with_param("max_tokens", json!(20));
    assert_eq!(written(&request, "max_tokens"), 20);
}

#[test]
fn other_maps_of_fields_write_each_name_once() {
    let metadata = Metadata::new().with_user_id("a").with_custom("user_id", json!("b"));
    assert_eq!(written(&metadata, "user_id"), "b");
    let metadata = RequestMetadata::new().with_user_id("a").with_custom("userId", json!("b"));
    assert_eq!(written(&metadata, "userId"), "b");

    let mut call = ToolCall { id: Some("a".into()), ..ToolCall::default() };
    call.extra.insert("id".into(), json!("b"));
    assert_eq!(written(&call, "id"), "b");
}

#[test]
fn typed_settings_alone_are_written_as_they_are() {
    let text = serde_json::to_string(&GenerationConfig::default()).unwrap();
    assert!(text.contains(r#""temperature":0.7,"#), "{text}");
}
