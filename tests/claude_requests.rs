//! Claude request options, as Anthropic's API reference documents them.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

mod common;

use common::client;
use mockito::{Matcher, Mock, Server, ServerGuard};
use serde_json::{json, Value};
use threatflux_vertex_rust_sdk::claude::{
    CacheControl, ContentBlock, DocumentSource, ImageSource, Message, MessageRequest, RequestTool,
    Role, ThinkingConfig, ThinkingEffort, Tool, WebSearchTool,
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
