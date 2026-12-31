//! Replies and tools with fields or values that this version does not know.

use serde_json::{json, Value};
use threatflux_vertex_rust_sdk::types::{Part, RetrievalTool, Tool};

const KEY: &str = "synthetic-value-for-tests";

fn part(json: &Value) -> Part {
    let part: Part = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(serde_json::to_value(&part).unwrap(), *json, "the part changed on the way back");
    part
}

#[test]
fn a_thought_with_unfamiliar_annotations_is_not_answer_text() {
    for annotation in [
        json!({"mediaResolution": {"level": "MEDIA_RESOLUTION_NEW"}}),
        json!({"mediaResolution": "MEDIA_RESOLUTION_HIGH"}),
        json!({"videoMetadata": {"fps": "fast", "newField": 1}}),
        json!({"speechMetadata": ["calm"]}),
        json!({"imageMetadata": 7}),
        json!({"mediaProcessing": {"strategy": "AGENTIC"}}),
        json!({"thoughtSignature": {"data": "c2ln"}}),
    ] {
        let mut thought = json!({"text": "Let me think.", "thought": true});
        thought.as_object_mut().unwrap().extend(annotation.as_object().unwrap().clone());

        let thought = part(&thought);
        assert_eq!(thought.as_text(), None, "{annotation}");
        assert_eq!(thought.as_thinking(), Some("Let me think."), "{annotation}");
    }
}

#[test]
fn an_unfamiliar_thought_flag_is_not_answer_text() {
    for flag in [json!(1), json!({"kind": "summary"})] {
        assert_eq!(part(&json!({"text": "Let me think.", "thought": flag})).as_text(), None);
    }
}

#[test]
fn an_answer_with_unfamiliar_annotations_is_still_answer_text() {
    let resolution = json!({"level": "MEDIA_RESOLUTION_NEW"});
    for answer in [
        json!({"text": "Hello", "mediaResolution": resolution}),
        json!({"text": "Hello", "thought": false, "mediaResolution": resolution}),
    ] {
        assert_eq!(part(&answer).as_text(), Some("Hello"));
        assert_eq!(part(&answer).as_thinking(), None);
    }
}

#[test]
fn debug_output_hides_the_key_of_a_tool_that_does_not_parse() {
    for (name, config) in [
        ("exaAiSearch", json!({"api_key": KEY, "customConfigs": "not an object"})),
        ("exaAiSearch", json!({"apiKey": KEY, "customConfigs": ["not", "an object"]})),
        ("parallelAiSearch", json!({"api_key": KEY, "customConfigs": 5})),
        ("newSearch", json!({"auth": [{"key": KEY}]})),
    ] {
        let tool: Tool = serde_json::from_value(json!({ name: config })).unwrap();
        assert!(matches!(tool, Tool::Other(_)), "{name} was read as a known tool");
        for debug in [format!("{tool:?}"), format!("{tool:#?}")] {
            assert!(debug.contains(name) && !debug.contains(KEY), "{debug}");
        }
        assert_eq!(serde_json::to_value(&tool).unwrap(), json!({ name: config }));
    }
    assert!(!format!("{:?}", Tool::Other(json!([KEY]))).contains(KEY));
}

#[test]
fn debug_output_hides_the_key_of_an_external_search_api() {
    let api = json!({"endpoint": "https://example.com", "apiAuth": {"apiKeyConfig": KEY}});
    let tool =
        Tool::retrieval(RetrievalTool { external_api: Some(api), ..RetrievalTool::default() });
    let debug = format!("{tool:?}");
    assert!(debug.contains("apiAuth") && !debug.contains(KEY), "{debug}");
}
