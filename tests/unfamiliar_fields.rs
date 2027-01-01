//! Replies and tools with fields or values that this version does not know.

use serde::{Deserialize, Serialize};
use serde_json::{json, value::Serializer, Value};
use threatflux_vertex_rust_sdk::{
    claude::{ContentBlock, MessageRequest},
    models::{CountTokensRequest, GenerateContentRequest},
    types::{Part, RetrievalTool, Tool},
};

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
fn text_beside_a_thought_in_words_is_kept_but_is_not_answer_text() {
    let both = part(&json!({"text": "Unclear.", "thought": "Let me think."}));
    assert_eq!(both.as_text(), None);
    assert_eq!(both.as_thinking(), Some("Let me think."));

    let signed = part(&json!({"thought": "Let me think.", "thoughtSignature": "c2ln"}));
    assert_eq!(signed.as_text(), None);
    assert_eq!(signed.as_thinking(), Some("Let me think."));
    assert_eq!(signed.thought_signature(), Some("c2ln"));
}

#[test]
fn a_thought_in_words_alone_is_a_thinking_part() {
    let thinking = part(&json!({"thought": "Let me think."}));
    assert!(matches!(&thinking, Part::Thinking { thought } if thought == "Let me think."));
    assert_eq!(thinking.as_text(), None);
    assert_eq!(thinking.as_thinking(), Some("Let me think."));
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
        ("exaAiSearch", json!({"apiKey": KEY, "customConfigs": "not an object"})),
        ("exaAiSearch", json!({"apiKey": KEY, "customConfigs": ["not", "an object"]})),
        ("parallelAiSearch", json!({"apiKey": KEY, "customConfigs": 5})),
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
fn debug_output_hides_nested_credentials_of_known_search_tools() {
    let configs = json!({"contents": {"headers": [{"authorization": KEY}]}});
    let exa = json!({"exaAiSearch": {"apiKey": KEY, "customConfigs": configs}});
    let parallel = json!({"parallelAiSearch": {"apiKey": KEY, "customConfigs": configs}});
    for json in [exa, parallel] {
        let tool: Tool = serde_json::from_value(json.clone()).unwrap();
        assert!(matches!(tool, Tool::ExaAiSearch { .. } | Tool::ParallelAiSearch { .. }));
        for debug in [format!("{tool:?}"), format!("{tool:#?}")] {
            assert!(debug.contains("contents") && !debug.contains(KEY), "{debug}");
        }
        assert_eq!(serde_json::to_value(&tool).unwrap(), json);
    }
}

#[test]
fn debug_output_hides_the_key_of_an_external_search_api() {
    let api = json!({"endpoint": "https://example.com", "apiAuth": {"apiKeyConfig": KEY}});
    let tool =
        Tool::retrieval(RetrievalTool { external_api: Some(api), ..RetrievalTool::default() });
    let debug = format!("{tool:?}");
    assert!(debug.contains("apiAuth") && !debug.contains(KEY), "{debug}");
}

#[test]
fn tool_records_of_google_go_back_unchanged() {
    for (name, output) in [("toolCall", "args"), ("toolResponse", "response")] {
        for record in [
            json!({"id": "1", "toolType": "NEW", output: {"q": "a"}, "status": {"code": 3}}),
            json!({"id": "1", "serverField": ["a", 1]}),
            json!({"toolType": ""}),
            json!({}),
        ] {
            for signature in [None, Some("c2ln")] {
                let mut json = json!({ name: record });
                if let Some(signature) = signature {
                    json["thoughtSignature"] = json!(signature);
                }
                let part = part(&json);
                assert_eq!(part.thought_signature(), signature);
                let (tool_type, extra) = part.as_tool_call().map_or_else(
                    || part.as_tool_response().map(|tool| (&tool.tool_type, &tool.extra)).unwrap(),
                    |tool| (&tool.tool_type, &tool.extra),
                );
                assert_eq!(tool_type.as_deref(), record["toolType"].as_str());
                assert_eq!(extra.get("status"), record.get("status"));
                assert_eq!(extra.get("serverField"), record.get("serverField"));
            }
        }
    }
}

#[test]
fn unfamiliar_fields_of_every_part_go_back_unchanged() {
    let nested = json!({"new": [1, {"a": null}]});
    let text = part(&json!({"text": "Hello", "newField": nested}));
    assert_eq!(text.as_text(), Some("Hello"));

    let call = json!({"id": "7", "name": "add", "args": {"a": 1}, "newField": nested});
    let call = part(&json!({"functionCall": call, "thoughtSignature": "c2ln"}));
    assert_eq!(call.as_function_call().unwrap().name, "add");
    assert_eq!(call.thought_signature(), Some("c2ln"));

    let response = json!({"name": "add", "response": {"sum": 3}, "parts": [nested]});
    let response = part(&json!({ "functionResponse": response }));
    assert_eq!(response.as_function_response().unwrap().response["sum"], 3);

    let media = json!({"mimeType": "image/png", "data": "aW1n", "displayName": "chart"});
    assert_eq!(part(&json!({ "inlineData": media })).as_inline_data().unwrap().data, "aW1n");
    let file = json!({"mimeType": "image/png", "fileUri": "gs://b/a", "displayName": "chart"});
    assert_eq!(part(&json!({ "fileData": file })).as_file_data().unwrap().file_uri, "gs://b/a");

    let code = json!({"language": "PYTHON", "code": "1", "newField": nested});
    assert_eq!(part(&json!({ "executableCode": code })).as_executable_code().unwrap().code, "1");
    let result = json!({"outcome": "OUTCOME_OK", "output": "1", "newField": nested});
    let result = part(&json!({ "codeExecutionResult": result }));
    assert_eq!(result.as_code_execution_result().unwrap().output, "1");
}

#[test]
fn null_and_omitted_fields_go_back_as_they_came() {
    for json in [
        json!({"toolResponse": {"response": null}}),
        json!({"toolResponse": {}}),
        json!({"toolCall": {"id": null, "toolType": null, "args": null}}),
        json!({"functionCall": {"id": null, "name": "now"}}),
        json!({"functionCall": {"name": "now", "args": {}}}),
        json!({"text": "Hello", "thought": null, "thoughtSignature": null}),
        json!({"text": "Hello", "thoughtSignature": "c2ln", "videoMetadata": null}),
        json!({"executableCode": {"code": "1"}}),
        json!({"codeExecutionResult": {"outcome": "OUTCOME_OK", "output": ""}}),
        json!({"codeExecutionResult": {"outcome": "OUTCOME_OK"}}),
    ] {
        assert!(!matches!(part(&json), Part::Other(_)), "{json}");
    }
    // Vertex does not send this, but it is not lost either.
    let output = part(&json!({"codeExecutionResult": {"output": null}}));
    assert!(matches!(output, Part::Other(_)));

    let now = part(&json!({"functionCall": {"id": null, "name": "now"}}));
    assert_eq!(now.as_function_call().unwrap().name, "now");
}

#[test]
fn annotations_can_be_added_to_a_part_with_unfamiliar_fields() {
    let video = json!({"mimeType": "video/mp4", "fileUri": "gs://b/a", "displayName": "clip"});
    let clip = part(&json!({ "fileData": video })).with_media_processing("AGENTIC");
    let expected = json!({"fileData": video, "mediaProcessing": "AGENTIC"});
    assert_eq!(serde_json::to_value(clip).unwrap(), expected);
}

#[test]
fn parts_without_unfamiliar_fields_keep_their_own_variant() {
    let call = part(&json!({"functionCall": {"name": "now", "args": {}}}));
    assert!(matches!(call, Part::FunctionCall { .. }), "{call:?}");
    assert!(matches!(part(&json!({"text": "Hello"})), Part::Text { .. }));
    let silent = part(&json!({"codeExecutionResult": {"outcome": "OUTCOME_OK"}}));
    assert!(matches!(silent, Part::CodeExecutionResult { .. }), "{silent:?}");
}

#[test]
fn new_options_of_tools_survive_a_round_trip() {
    let declaration = json!({"name": "add", "description": "Add", "parameters": {}});
    let mut newer = declaration.clone();
    newer["newOption"] = json!(null);
    let tools = json!([
        {"urlContext": {"newOption": true}},
        {"googleSearch": {"searchTypes": {"newSearch": {}}}},
        {"googleSearch": {}, "urlContext": {}},
        {"codeExecution": {}, "newTool": {}},
        {"functionDeclarations": [newer]},
        {"retrieval": {"vertexAiSearch": {"datastore": "d", "newOption": 1}}},
        {"exaAiSearch": {"apiKey": KEY, "newOption": 1}},
        {"newTool": {}},
    ]);
    for json in tools.as_array().unwrap() {
        let tool: Tool = serde_json::from_value(json.clone()).unwrap();
        assert!(matches!(tool, Tool::Other(_)), "{tool:?}");
        assert!(!format!("{tool:?}").contains(KEY));
        assert_eq!(&serde_json::to_value(tool).unwrap(), json);
    }

    let contents = json!([{"role": "user", "parts": [{"text": "Hi"}]}]);
    let request = json!({"contents": contents, "tools": tools});
    let read: GenerateContentRequest = serde_json::from_value(request.clone()).unwrap();
    assert_eq!(serde_json::to_value(&read).unwrap(), request);
    let count = serde_json::to_value(CountTokensRequest::from(&read)).unwrap();
    assert_eq!(count["tools"], tools);

    let known: Tool =
        serde_json::from_value(json!({"functionDeclarations": [declaration]})).unwrap();
    assert!(matches!(known, Tool::FunctionCalling { .. }));
}

/// A call on the type goes to the trait too, not to the derived form behind it.
#[test]
fn calls_on_a_type_keep_every_field() {
    let block = json!({"type": "text", "text": "Hi", "future": 1});
    let read = ContentBlock::deserialize(&block).unwrap();
    assert_eq!(ContentBlock::serialize(&read, Serializer).unwrap(), block);

    let text = json!({"text": "Hi", "future": 1});
    assert_eq!(Part::serialize(&Part::deserialize(&text).unwrap(), Serializer).unwrap(), text);

    let tool = json!({"urlContext": {"newOption": true}});
    assert_eq!(Tool::serialize(&Tool::deserialize(&tool).unwrap(), Serializer).unwrap(), tool);

    // Each name is written once.
    let request = MessageRequest::new().with_param("max_tokens", json!(9));
    let mut written = Vec::new();
    MessageRequest::serialize(&request, &mut serde_json::Serializer::new(&mut written)).unwrap();
    assert_eq!(String::from_utf8(written).unwrap().matches("max_tokens").count(), 1);
}
