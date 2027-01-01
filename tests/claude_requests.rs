//! Claude request options, as Anthropic's API reference documents them.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

mod common;

use common::client;
use mockito::{Matcher, Mock, Server, ServerGuard};
use serde_json::{json, Value};
use threatflux_vertex_rust_sdk::claude::{
    CacheControl, ContentBlock, DocumentSource, ImageSource, Message, MessageRequest, RequestTool,
    Role, SystemPrompt, ThinkingConfig, ThinkingEffort, Tool, WebSearchTool,
};

const MODELS: &str = "/v1/projects/test-project/locations/global/publishers/anthropic/models";

async fn raw_predict(server: &mut ServerGuard, model: &str, body: Value, reply: Value) -> Mock {
    server
        .mock("POST", format!("{MODELS}/{model}:rawPredict").as_str())
        .match_header("authorization", "Bearer test-token")
        .match_body(Matcher::Json(body))
        .with_body(reply.to_string())
        .create_async()
        .await
}

/// The body that the client sends for a request.
async fn sent(request: MessageRequest, body: Value) {
    let mut server = Server::new_async().await;
    let reply = json!({"id": "msg_1", "type": "message", "role": "assistant", "content": []});
    let mock = raw_predict(&mut server, "claude-opus-5-5", body, reply).await;
    client(&server).await.claude_message("claude-opus-5-5", &request).await.unwrap();
    mock.assert_async().await;
}

fn user(content: Vec<ContentBlock>) -> MessageRequest {
    MessageRequest::new().add_message(Message::new(Role::User, content))
}

#[tokio::test]
async fn caches_single_blocks_tools_and_the_system_prompt() {
    let hour = CacheControl::ephemeral_1h();
    let request = user(vec![
        ContentBlock::text("Long guide").with_cache_control(&CacheControl::ephemeral()),
        ContentBlock::text("Question"),
    ])
    .system("replaced")
    .system_blocks(&[ContentBlock::text("Rules").with_cache_control(&hour)])
    .add_request_tool(
        RequestTool::from(Tool::new("lookup", "Look up", json!({"type": "object"})))
            .with_field("strict", json!(true))
            .with_cache_control(&hour),
    );
    sent(
        request,
        json!({
            "anthropic_version": "vertex-2023-10-16",
            "max_tokens": 256,
            "system": [{
                "type": "text", "text": "Rules",
                "cache_control": {"type": "ephemeral", "ttl": "1h"}
            }],
            "messages": [{"role": "user", "content": [
                {"type": "text", "text": "Long guide", "cache_control": {"type": "ephemeral"}},
                {"type": "text", "text": "Question"},
            ]}],
            "tools": [{
                "name": "lookup", "description": "Look up", "input_schema": {"type": "object"},
                "strict": true, "cache_control": {"type": "ephemeral", "ttl": "1h"}
            }],
        }),
    )
    .await;

    // The newest call wins.
    let request = MessageRequest::new().system_blocks(&[]).system("text");
    assert_eq!(serde_json::to_value(request).unwrap()["system"], "text");
}

fn request_with_documents() -> MessageRequest {
    let pdf = DocumentSource::base64("application/pdf", "JVBERi0=");
    user(vec![
        ContentBlock::document(pdf).with_title("Report").with_context("Draft of May"),
        ContentBlock::text_document("The grass is green.").with_citations(false),
        ContentBlock::tool_result_blocks(
            "toolu_1",
            &[
                ContentBlock::content_document(&[ContentBlock::text("One")]),
                ContentBlock::Image { source: ImageSource::base64("image/png", "iVBORw0=") },
            ],
        ),
    ])
    .enable_citations()
}

#[tokio::test]
async fn citations_are_a_setting_of_each_document() {
    sent(
        request_with_documents(),
        json!({
            "anthropic_version": "vertex-2023-10-16",
            "max_tokens": 256,
            "messages": [{"role": "user", "content": [
                {
                    "type": "document",
                    "source": {
                        "type": "base64", "media_type": "application/pdf", "data": "JVBERi0="
                    },
                    "title": "Report", "context": "Draft of May",
                    "citations": {"enabled": true},
                },
                {
                    "type": "document",
                    "source": {
                        "type": "text", "media_type": "text/plain", "data": "The grass is green."
                    },
                    "citations": {"enabled": false},
                },
                {"type": "tool_result", "tool_use_id": "toolu_1", "content": [
                    {
                        "type": "document",
                        "source": {"type": "content", "content": [{"type": "text", "text": "One"}]},
                        "citations": {"enabled": true},
                    },
                    {
                        "type": "image",
                        "source": {
                            "type": "base64", "media_type": "image/png", "data": "iVBORw0="
                        }
                    },
                ]},
            ]}],
        }),
    )
    .await;
}

#[tokio::test]
async fn sends_client_tools_and_fast_mode() {
    let mut server = Server::new_async().await;
    let tools = json!([
        {"type": "bash_20250124", "name": "bash"},
        {
            "type": "text_editor_20250728", "name": "str_replace_based_edit_tool",
            "max_characters": 10_000
        },
        {"type": "memory_20250818", "name": "memory"},
        {"type": "computer_toolset_20260801", "configs": {"zoom": {"enabled": false}}},
        {"type": "browser_toolset_20260801"},
        {
            "type": "web_search_20250305", "name": "web_search",
            "cache_control": {"type": "ephemeral"}
        },
    ]);
    let mock = server
        .mock("POST", format!("{MODELS}/claude-opus-5-5:rawPredict").as_str())
        .match_header("anthropic-beta", "fast-mode-2026-02-01,web-search-2025-03-05,x-1")
        .match_body(Matcher::PartialJson(json!({"speed": "fast", "tools": tools})))
        .with_body(r#"{"id":"m","type":"message","role":"assistant","content":[]}"#)
        .create_async()
        .await;
    let request = [
        RequestTool::bash(),
        RequestTool::text_editor(Some(10_000)),
        RequestTool::memory(),
        RequestTool::computer_toolset().with_field("configs", json!({"zoom": {"enabled": false}})),
        RequestTool::browser_toolset(),
        RequestTool::from(WebSearchTool::new()).with_cache_control(&CacheControl::ephemeral()),
    ]
    .into_iter()
    .fold(MessageRequest::new().fast_mode(), MessageRequest::add_request_tool)
    .enable_beta_features(vec!["x-1".to_string()]);
    client(&server).await.claude_message("claude-opus-5-5", &request).await.unwrap();
    mock.assert_async().await;

    let read: Vec<RequestTool> = serde_json::from_value(tools).unwrap();
    assert_eq!(read, request.tools.unwrap());
}

#[tokio::test]
async fn counts_the_tokens_of_a_request() {
    let mut server = Server::new_async().await;
    let body = json!({
        "anthropic_version": "vertex-2023-10-16",
        "model": "claude-opus-5-5",
        "system": "Be brief",
        "messages": [{"role": "user", "content": [{"type": "text", "text": "Hi"}]}],
        "thinking": {"type": "adaptive"},
        "output_config": {"effort": "high"},
        "tools": [{"type": "bash_20250124", "name": "bash"}],
        "context_management": {"edits": []},
    });
    let mock = raw_predict(&mut server, "count-tokens", body, json!({"input_tokens": 2095})).await;
    let request = MessageRequest::new()
        .system("Be brief")
        .add_user_message("Hi")
        .max_tokens(1000)
        .temperature(0.5)
        .add_stop_sequence("END")
        .thinking(ThinkingConfig::adaptive(ThinkingEffort::High))
        .add_request_tool(RequestTool::bash())
        .with_param("context_management", json!({"edits": []}));
    let client = client(&server).await;
    assert_eq!(client.claude_count_tokens("claude-opus-5-5", &request).await.unwrap(), 2095);
    assert!(client.claude_count_tokens("gemini-3.8-flash", &request).await.is_err());
    mock.assert_async().await;
}

#[test]
fn stored_blocks_and_tools_keep_their_options() {
    let block = ContentBlock::document(DocumentSource::base64("application/pdf", "JVBERi0="))
        .with_title("Report")
        .with_cache_control(&CacheControl::ephemeral_1h());
    let json = serde_json::to_string(&block).unwrap();
    assert_eq!(serde_json::from_str::<ContentBlock>(&json).unwrap(), block);

    let tool = Tool::new("lookup", "Look up", json!({"type": "object"}));
    for tool in [
        RequestTool::from(tool.clone()),
        RequestTool::from(tool).with_field("strict", json!(true)),
        RequestTool::from(WebSearchTool::new().with_max_uses(Some(3))),
        RequestTool::memory(),
    ] {
        let json = serde_json::to_string(&tool).unwrap();
        assert_eq!(serde_json::from_str::<RequestTool>(&json).unwrap(), tool);
    }
}

/// Read a block, tool or request from JSON and write it again.
fn reread<T: serde::Serialize + serde::de::DeserializeOwned>(json: &Value) -> Value {
    serde_json::to_value(serde_json::from_value::<T>(json.clone()).unwrap()).unwrap()
}

#[test]
fn a_raw_system_prompt_wins_in_either_order() {
    let raw = json!([{"type": "text", "text": "raw", "future": true}]);
    let blocks = [ContentBlock::text("typed")];
    for value in [json!("raw"), raw] {
        let new = MessageRequest::new;
        for request in [
            new().with_param("system", value.clone()).system("typed"),
            new().system("typed").with_param("system", value.clone()),
            new().with_param("system", value.clone()).system_blocks(&blocks),
            new().system_blocks(&blocks).with_param("system", value.clone()),
        ] {
            let json = serde_json::to_value(&request).unwrap();
            assert_eq!(json["system"], value);
            assert_eq!(reread::<MessageRequest>(&json), json);
        }
    }
}

#[test]
fn the_newest_typed_system_prompt_wins_and_can_be_read_back() {
    let blocks = vec![ContentBlock::text("Rules").with_cache_control(&CacheControl::ephemeral())];
    let new = MessageRequest::new;
    for (request, system) in [
        (new().system_blocks(&blocks).system("text"), SystemPrompt::from("text")),
        (new().system("text").system_blocks(&blocks), SystemPrompt::from(blocks.clone())),
    ] {
        assert_eq!(request.system, Some(system));
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(serde_json::from_str::<MessageRequest>(&json).unwrap(), request);
    }
}

#[test]
fn other_fields_of_blocks_and_tools_survive_a_round_trip() {
    let png = ImageSource::base64("image/png", "iVBORw0=");
    let blocks = [
        ContentBlock::text("hi"),
        ContentBlock::Image { source: png },
        ContentBlock::document(DocumentSource::base64("application/pdf", "JVBERi0=")),
        ContentBlock::ToolUse { id: "t1".into(), name: "f".into(), input: json!({"a": 1}) },
        ContentBlock::tool_result("t1", Some("done".into())),
        ContentBlock::Thinking { thinking: "Hm".into(), signature: Some("sig".into()) },
        ContentBlock::RedactedThinking { data: "x".into() },
    ];
    for block in blocks {
        let plain = serde_json::to_value(&block).unwrap();
        assert_eq!(serde_json::from_value::<ContentBlock>(plain).unwrap(), block);
        for value in [json!(true), json!({"a": [1, null]}), Value::Null] {
            let changed = block.clone().with_field("future", value);
            let json = serde_json::to_value(&changed).unwrap();
            assert_eq!(reread::<ContentBlock>(&json), json);
            // The kind of the block still shows.
            let read: ContentBlock = serde_json::from_value(json).unwrap();
            assert_eq!(read.typed().as_ref(), &block);
        }
    }

    // A new field further down counts too.
    for new in [json!(1), Value::Null] {
        nested_fields_survive_a_round_trip(&new);
    }
}

fn nested_fields_survive_a_round_trip(new: &Value) {
    for block in [
        json!({"type": "image", "source": {
            "type": "base64", "media_type": "image/png", "data": "iVBORw0=", "future": new}}),
        json!({"type": "text", "text": "Green", "citations": [{
            "type": "char_location", "cited_text": "Green", "document_index": 0,
            "document_title": null, "start_char_index": 0, "end_char_index": 5, "future": new}]}),
        json!({"type": "web_search_tool_result", "tool_use_id": "s1", "content": [{
            "type": "web_search_result", "url": "https://example.com", "title": "E",
            "future": new}]}),
    ] {
        assert_eq!(reread::<ContentBlock>(&block), block);
        let read: ContentBlock = serde_json::from_value(block).unwrap();
        assert!(!matches!(read.typed().as_ref(), ContentBlock::Other(_)));
    }
    let tool = json!({"type": "web_search_20250305", "name": "web_search",
        "user_location": {"type": "approximate", "city": "Paris", "future": new}});
    assert_eq!(reread::<RequestTool>(&tool), tool);
}

#[test]
fn ordinary_reply_blocks_keep_their_variants() {
    for block in [
        json!({"type": "text", "text": "Hi", "citations": null}),
        json!({"type": "text", "text": "", "citations": []}),
        json!({"type": "thinking", "thinking": "", "signature": null}),
        json!({"type": "text", "text": "Green", "citations": [{
            "type": "char_location", "cited_text": "Green", "document_index": 0,
            "document_title": null, "file_id": null, "start_char_index": 0,
            "end_char_index": 5}]}),
        json!({"type": "web_search_tool_result", "tool_use_id": "s1", "content": [{
            "type": "web_search_result", "url": "https://example.com", "title": "E",
            "encrypted_content": "x", "page_age": null}]}),
        json!({"type": "tool_use", "id": "t1", "name": "f", "input": {},
            "caller": {"type": "direct"}}),
    ] {
        let read: ContentBlock = serde_json::from_value(block).unwrap();
        assert!(!matches!(read, ContentBlock::Other(_)), "{read:?}");
    }
    // The same options say something new on objects that do not have them.
    for block in [
        json!({"type": "text", "text": "Hi", "page_age": null}),
        json!({"type": "text", "text": "Hi", "signature": null}),
        json!({"type": "thinking", "thinking": "Hm", "citations": []}),
        json!({"type": "redacted_thinking", "data": "x", "caller": {"type": "direct"}}),
        json!({"type": "image", "source": {
            "type": "base64", "media_type": "image/png", "data": "iVBORw0=", "file_id": null}}),
    ] {
        assert_eq!(reread::<ContentBlock>(&block), block);
    }
    let from_code = json!({"type": "tool_use", "id": "t1", "name": "f", "input": {},
        "caller": {"type": "code_execution_20260120", "tool_id": "s1"}});
    assert_eq!(reread::<ContentBlock>(&from_code), from_code);
    let unknown = ContentBlock::Other(json!({"type": "holographic"}));
    assert_eq!(unknown.typed().as_ref(), &unknown);
}
