use super::*;
use base64::Engine;
use serde_json::Value;

#[test]
fn builds_basic_request() {
    let request = MessageRequest::new()
        .max_tokens(1024)
        .system("You are helpful")
        .add_user_message("Hello")
        .stream(true);

    assert_eq!(request.messages.len(), 1);
    assert_eq!(request.max_tokens, 1024);
    assert_eq!(request.stream, Some(true));
    assert_eq!(request.anthropic_version, DEFAULT_VERTEX_ANTHROPIC_VERSION);
}

#[test]
fn tool_choice_defaults_to_auto() {
    let choice = ToolChoice::default();
    matches!(choice, ToolChoice::Auto);
}

#[test]
fn metadata_helpers_work() {
    let metadata =
        Metadata::new().with_user_id("user-123").with_custom("foo", serde_json::json!("bar"));
    assert_eq!(metadata.user_id, Some("user-123".to_string()));
    assert_eq!(metadata.custom.get("foo").unwrap(), &serde_json::json!("bar"));
}

#[test]
fn usage_total_tokens() {
    let usage = Usage {
        input_tokens: 10,
        output_tokens: 20,
        cache_creation_input_tokens: Some(30),
        cache_read_input_tokens: Some(40),
        ..Usage::default()
    };
    assert_eq!(usage.total(), 100);
}

#[test]
fn usage_roundtrips_prompt_cache_fields() {
    let payload = r#"{
        "input_tokens": 100,
        "output_tokens": 40,
        "cache_creation_input_tokens": 512,
        "cache_read_input_tokens": 384
    }"#;
    let usage: Usage = serde_json::from_str(payload).expect("usage should parse");
    assert_eq!(usage.cache_creation_input_tokens, Some(512));
    assert_eq!(usage.cache_read_input_tokens, Some(384));
    let re = serde_json::to_string(&usage).expect("usage should serialize");
    assert!(re.contains("\"cache_creation_input_tokens\":512"));
    assert!(re.contains("\"cache_read_input_tokens\":384"));
}

#[test]
fn usage_omits_cache_fields_when_absent() {
    let payload = r#"{"input_tokens": 5, "output_tokens": 7}"#;
    let usage: Usage = serde_json::from_str(payload).expect("usage should parse");
    assert_eq!(usage.cache_creation_input_tokens, None);
    assert_eq!(usage.cache_read_input_tokens, None);
    let re = serde_json::to_string(&usage).expect("usage should serialize");
    assert!(!re.contains("cache_creation_input_tokens"));
    assert!(!re.contains("cache_read_input_tokens"));
}

#[test]
fn content_block_delta_roundtrips_thinking() {
    let payload = r#"{
        "type": "thinking_delta",
        "thinking": "reasoning chunk"
    }"#;
    let delta: ContentBlockDelta = serde_json::from_str(payload).expect("delta should parse");
    assert_eq!(delta.block_type, "thinking_delta");
    assert_eq!(delta.thinking.as_deref(), Some("reasoning chunk"));
    assert!(delta.signature.is_none());
    let re = serde_json::to_string(&delta).expect("delta should serialize");
    assert!(!re.contains("signature"));
}

#[test]
fn content_block_delta_roundtrips_signature() {
    let payload = r#"{
        "type": "signature_delta",
        "signature": "sig-chunk-abc"
    }"#;
    let delta: ContentBlockDelta = serde_json::from_str(payload).expect("delta should parse");
    assert_eq!(delta.block_type, "signature_delta");
    assert!(delta.thinking.is_none());
    assert_eq!(delta.signature.as_deref(), Some("sig-chunk-abc"));
    let re = serde_json::to_string(&delta).expect("delta should serialize");
    assert!(re.contains("\"signature\":\"sig-chunk-abc\""));
}

#[test]
fn parses_tool_argument_delta_json_fragment() {
    let payload = r#"{
        "type": "content_block_delta",
        "index": 0,
        "delta": {
            "type": "input_json_delta",
            "partial_json": "{\"city\":\"Seat"
        }
    }"#;

    let event: StreamEvent = serde_json::from_str(payload).expect("event should parse");
    match event {
        StreamEvent::ContentBlockDelta { delta, .. } => {
            assert_eq!(delta.block_type, "input_json_delta");
            assert!(delta.text.is_none());
            assert_eq!(delta.partial_json.as_deref(), Some("{\"city\":\"Seat"));
        }
        other => panic!("unexpected event variant: {other:?}"),
    }
}

#[test]
fn document_source_from_bytes_encodes_base64() {
    let source = DocumentSource::from_bytes("application/pdf", b"hello world");

    match source {
        DocumentSource::Base64 { media_type, data } => {
            assert_eq!(media_type, "application/pdf");
            assert_eq!(data, base64::engine::general_purpose::STANDARD.encode(b"hello world"));
        }
    }
}

#[test]
fn document_block_serializes_to_expected_shape() {
    let block = ContentBlock::Document {
        source: DocumentSource::base64("application/pdf", "ZGF0YQ==".to_string()),
    };

    let value = serde_json::to_value(&block).expect("serialize document block");
    let expected = serde_json::json!({
        "type": "document",
        "source": {
            "type": "base64",
            "media_type": "application/pdf",
            "data": "ZGF0YQ=="
        }
    });

    assert_eq!(value, expected);
}

#[test]
fn web_search_tool_serializes() {
    let tool = WebSearchTool::new()
        .with_max_uses(Some(3))
        .with_allowed_domains(Some(vec!["example.com".to_string()]))
        .with_user_location(Some(WebSearchUserLocation {
            location_type: WebSearchLocationType::Approximate,
            city: Some("San Francisco".to_string()),
            region: Some("California".to_string()),
            country: Some("US".to_string()),
            timezone: Some("America/Los_Angeles".to_string()),
        }));

    let value = serde_json::to_value(&tool).expect("serialize web search tool");
    assert_eq!(value.get("type").and_then(|v| v.as_str()), Some("web_search_20250305"));
    assert_eq!(value.get("name").and_then(|v| v.as_str()), Some("web_search"));
    assert_eq!(value.get("allowed_domains").and_then(|v| v.as_array()).map(Vec::len), Some(1));
    assert!(value.get("user_location").is_some());
}

#[test]
fn message_request_adds_web_search_tool() {
    let request = MessageRequest::new().add_web_search_tool(WebSearchTool::new());
    let tools = request.tools.expect("web search tool attached");
    assert_eq!(tools.len(), 1);
    assert!(matches!(tools[0], RequestTool::WebSearch(_)));
}

#[test]
fn parses_web_search_tool_result() {
    let block: ContentBlock = serde_json::from_value(serde_json::json!({
        "type": "web_search_tool_result",
        "tool_use_id": "srvtoolu_123",
        "content": [
            {
                "type": "web_search_result",
                "url": "https://example.com",
                "title": "Example",
                "page_age": "April 30, 2025"
            }
        ]
    }))
    .expect("parse web search tool result");

    match block {
        ContentBlock::WebSearchToolResult { tool_use_id, content } => {
            assert_eq!(tool_use_id, "srvtoolu_123");
            match content {
                WebSearchToolContent::Results(results) => {
                    assert_eq!(results.len(), 1);
                    assert_eq!(results[0].url, "https://example.com");
                }
                WebSearchToolContent::Error(_) => panic!("expected results variant"),
            }
        }
        other => panic!("unexpected block variant: {other:?}"),
    }
}

#[test]
fn parses_web_search_tool_error() {
    let block: ContentBlock = serde_json::from_value(serde_json::json!({
        "type": "web_search_tool_result",
        "tool_use_id": "srvtoolu_err",
        "content": {
            "type": "web_search_tool_result_error",
            "error_code": "max_uses_exceeded"
        }
    }))
    .expect("parse web search tool error");

    match block {
        ContentBlock::WebSearchToolResult { tool_use_id, content } => {
            assert_eq!(tool_use_id, "srvtoolu_err");
            match content {
                WebSearchToolContent::Error(error) => {
                    assert!(matches!(error.error_code, WebSearchErrorCode::MaxUsesExceeded));
                }
                WebSearchToolContent::Results(_) => panic!("expected error variant"),
            }
        }
        other => panic!("unexpected block variant: {other:?}"),
    }
}

#[test]
fn adaptive_thinking_serializes() {
    let config = ThinkingConfig::adaptive(ThinkingEffort::High);
    let value = serde_json::to_value(&config).unwrap();
    assert_eq!(value["type"], "adaptive");
    assert_eq!(value["effort"], "high");
    assert!(value.get("budget_tokens").is_none());
}

#[test]
fn adaptive_thinking_with_display_omitted() {
    let config = ThinkingConfig::adaptive(ThinkingEffort::Max).with_display_omitted();
    let value = serde_json::to_value(&config).unwrap();
    assert_eq!(value["type"], "adaptive");
    assert_eq!(value["effort"], "max");
    assert_eq!(value["display"], "omitted");
}

#[test]
fn thinking_effort_all_levels() {
    for (effort, expected) in [
        (ThinkingEffort::Low, "low"),
        (ThinkingEffort::Medium, "medium"),
        (ThinkingEffort::High, "high"),
        (ThinkingEffort::Xhigh, "xhigh"),
        (ThinkingEffort::Max, "max"),
    ] {
        let json = serde_json::to_value(effort).unwrap();
        assert_eq!(json.as_str().unwrap(), expected);
    }
}

#[test]
fn output_config_json_schema_serializes() {
    let config = OutputConfig::json_schema(
        "person",
        serde_json::json!({
            "type": "object",
            "properties": { "name": { "type": "string" } },
            "required": ["name"]
        }),
    );
    let value = serde_json::to_value(&config).unwrap();
    assert_eq!(value["format"]["type"], "json_schema");
    assert_eq!(value["format"]["name"], "person");
}

#[test]
fn message_request_with_output_config_and_citations() {
    let request = MessageRequest::new()
        .max_tokens(1024)
        .add_user_message("Extract data")
        .output_config(OutputConfig::json_schema("data", serde_json::json!({})))
        .enable_citations();

    assert!(request.output_config.is_some());
    assert!(request.citations.as_ref().unwrap().enabled);
}

fn reply_with_new_values() -> Value {
    serde_json::json!({
        "id": "msg_1", "type": "message", "role": "assistant",
        "content": [
            {"type": "redacted_thinking", "data": "EmwKAhgB"},
            {"type": "text", "text": "Green", "citations": [{
                "type": "char_location", "cited_text": "The grass is green.",
                "document_index": 0, "document_title": null, "file_id": null,
                "start_char_index": 0, "end_char_index": 20
            }]},
            {"type": "web_search_tool_result", "tool_use_id": "srvtoolu_1", "content": {
                "type": "web_search_tool_result_error", "error_code": "request_too_large"}},
            {"type": "web_search_tool_result", "tool_use_id": "srvtoolu_2", "content": {
                "type": "web_search_tool_result_error", "error_code": "brand_new"}},
            {"type": "tool_use", "id": "toolu_1", "name": "screenshot", "input": {},
                "toolset_name": "computer"},
            {"type": "holographic", "payload": [1, 2]}
        ],
        "stop_reason": "schema_enforcement_failed",
        "stop_sequence": null,
        "usage": {"input_tokens": 3, "output_tokens": 40,
            "cache_creation": {"ephemeral_5m_input_tokens": 0, "ephemeral_1h_input_tokens": 9},
            "output_tokens_details": {"thinking_tokens": 30},
            "server_tool_use": {"web_search_requests": 1, "web_fetch_requests": 0},
            "service_tier": "standard"}
    })
}

#[test]
fn unknown_values_do_not_fail_a_reply() {
    let reply = reply_with_new_values();
    let message: MessageResponse = serde_json::from_value(reply.clone()).unwrap();
    assert_eq!(message.stop_reason, Some(StopReason::SchemaEnforcementFailed));
    assert_eq!(message.text(), "Green");
    let usage = message.usage.as_ref().unwrap();
    assert_eq!(usage.cache_creation.as_ref().unwrap().ephemeral_1h_input_tokens, 9);
    assert_eq!(usage.output_tokens_details.as_ref().unwrap().thinking_tokens, 30);
    assert!(
        matches!(&message.content[0], ContentBlock::RedactedThinking { data } if data == "EmwKAhgB")
    );
    assert!(matches!(
        &message.content[3],
        ContentBlock::WebSearchToolResult { content: WebSearchToolContent::Error(error), .. }
            if error.error_code == WebSearchErrorCode::Other("brand_new".into())
    ));
    let call = &message.content[4];
    assert_eq!(call.as_tool_use().map(|(id, name, _)| (id, name)), Some(("toolu_1", "screenshot")));
    assert_eq!(call.toolset_name(), Some("computer"));

    // Blocks can be sent back as they came.
    let sent = serde_json::to_value(&message.content).unwrap();
    for index in [0, 2, 3, 4, 5] {
        assert_eq!(sent[index], reply["content"][index]);
    }

    let reason: StopReason = serde_json::from_str("\"brand_new\"").unwrap();
    assert_eq!(reason, StopReason::Other("brand_new".into()));
    assert_eq!(serde_json::to_string(&reason).unwrap(), "\"brand_new\"");
}

#[test]
fn stream_events_keep_citations_and_unknown_events() {
    let event: StreamEvent = serde_json::from_value(serde_json::json!({
        "type": "content_block_delta", "index": 1, "delta": {
            "type": "citations_delta", "citation": {
                "type": "page_location", "cited_text": "Water", "document_index": 0,
                "document_title": "PDF", "start_page_number": 5, "end_page_number": 6}}
    }))
    .unwrap();
    assert!(matches!(
        event,
        StreamEvent::ContentBlockDelta { delta: ContentBlockDelta { citation: Some(citation), .. }, .. }
            if citation.start_page_number == Some(5)
    ));

    let event: StreamEvent = serde_json::from_value(serde_json::json!({
        "type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": null},
        "usage": {"input_tokens": null, "output_tokens": 7}
    }))
    .unwrap();
    assert!(matches!(event, StreamEvent::MessageDelta { usage, .. } if usage.output_tokens == 7));

    let unknown = serde_json::json!({"type": "brand_new", "value": 1});
    let event: StreamEvent = serde_json::from_value(unknown.clone()).unwrap();
    assert!(matches!(event, StreamEvent::Other(value) if value == unknown));
}

#[test]
fn stop_reason_context_window_exceeded_round_trip() {
    let reason = StopReason::ModelContextWindowExceeded;
    let json = serde_json::to_value(&reason).unwrap();
    assert_eq!(json, "model_context_window_exceeded");
    let parsed: StopReason = serde_json::from_value(json).unwrap();
    assert_eq!(parsed, StopReason::ModelContextWindowExceeded);
}

#[test]
fn web_search_v2_tool_serializes() {
    let tool = WebSearchTool::new_v2().with_max_uses(Some(5));
    let value = serde_json::to_value(&tool).unwrap();
    assert_eq!(value["type"], "web_search_20260209");
    assert_eq!(value["max_uses"], 5);
}

#[test]
fn tool_choice_none_variant() {
    // ToolChoice uses #[serde(untagged)], so None serializes as null
    let choice = ToolChoice::None;
    let json = serde_json::to_value(&choice).unwrap();
    assert!(json.is_null());
}

#[test]
fn content_block_delta_with_thinking() {
    let delta_json = serde_json::json!({
        "type": "thinking_delta",
        "thinking": "Let me think about this..."
    });
    let delta: ContentBlockDelta = serde_json::from_value(delta_json).unwrap();
    assert_eq!(delta.block_type, "thinking_delta");
    assert_eq!(delta.thinking.as_deref(), Some("Let me think about this..."));
}

#[test]
fn content_block_thinking_round_trip() {
    let block = ContentBlock::Thinking {
        thinking: "reasoning".to_string(),
        signature: Some("sig123".to_string()),
    };
    let value = serde_json::to_value(&block).unwrap();
    assert_eq!(value["type"], "thinking");
    assert_eq!(value["thinking"], "reasoning");
    assert_eq!(value["signature"], "sig123");

    let parsed: ContentBlock = serde_json::from_value(value).unwrap();
    assert_eq!(parsed, block);
}

#[test]
fn citations_config_serializes() {
    let config = CitationsConfig::enabled();
    let json = serde_json::to_value(&config).unwrap();
    assert_eq!(json["enabled"], true);
}
