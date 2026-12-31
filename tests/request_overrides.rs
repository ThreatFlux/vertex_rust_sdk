//! Requests whose typed fields are replaced with `with_extra` or `with_param`.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

mod common;

use common::{client, post};
use mockito::{Matcher, Mock, Server, ServerGuard};
use serde_json::{json, Value};
use std::convert::Infallible;
use threatflux_vertex_rust_sdk::claude::{CitationsConfig, MessageRequest, ToolChoice};
use threatflux_vertex_rust_sdk::types::{FunctionDeclaration, GenerationConfig, Tool};
use threatflux_vertex_rust_sdk::{CountTokensRequest, GenerateContentRequest};

const PARENT: &str = "projects/test-project/locations/global";

async fn generate(server: &mut ServerGuard, model: &str, body: Value, reply: Value) -> Mock {
    let path = format!("/v1/{PARENT}/publishers/google/models/{model}:generateContent");
    let reply = json!({"candidates": [{"content": reply, "finishReason": "STOP"}]});
    post(server, &path, body, &reply).await
}

fn answer() -> Value {
    json!({"role": "model", "parts": [{"text": "3"}]})
}

fn without_config(request: GenerateContentRequest) -> GenerateContentRequest {
    GenerateContentRequest { generation_config: None, ..request }
}

/// Run a function call and expect the conversation of the override in both turns.
async fn function_flow(question: Value) {
    let tools = json!([{"functionDeclarations": [
        {"name": "add", "description": "Add", "parameters": {"type": "object"}}
    ]}]);
    let call = json!({"role": "model", "parts": [
        {"functionCall": {"name": "add", "args": {"a": 1, "b": 2}}, "thoughtSignature": "c2ln"}
    ]});
    let result = json!({"role": "user", "parts": [
        {"functionResponse": {"name": "add", "response": {"sum": 3}}}
    ]});
    let mut server = Server::new_async().await;
    let model = "gemini-3.8-flash";
    let first = json!({"contents": [question], "tools": tools});
    let first = generate(&mut server, model, first, call.clone()).await;
    let second = json!({"contents": [question, call, result], "tools": tools});
    let second = generate(&mut server, model, second, answer()).await;

    let add = FunctionDeclaration {
        name: "add".to_string(),
        description: "Add".to_string(),
        parameters: json!({"type": "object"}),
    };
    let request = without_config(GenerateContentRequest::new("replaced"))
        .with_tools(vec![Tool::function_calling(vec![add])])
        .with_extra("contents", json!([question]));
    let reply = client(&server)
        .await
        .execute_function_calling_flow(model, &request, |_| Ok::<_, Infallible>(json!({"sum": 3})))
        .await
        .unwrap();
    assert_eq!(reply.text().as_deref(), Some("3"));
    first.assert_async().await;
    second.assert_async().await;
}

#[tokio::test]
async fn a_function_call_continues_the_conversation_that_was_sent() {
    function_flow(json!({"role": "user", "parts": [{"text": "1 + 2?"}]})).await;
    // This one has a field without a typed form.
    function_flow(json!({"role": "user", "parts": [{"text": "1 + 2?"}], "newField": 1})).await;
}

#[tokio::test]
async fn a_bare_cache_id_is_expanded_wherever_it_was_set() {
    let contents = json!([{"role": "user", "parts": [{"text": "Hi"}]}]);
    for request in [
        GenerateContentRequest::new("Hi").with_extra("cachedContent", json!("123")),
        GenerateContentRequest::new("Hi")
            .with_cached_content("replaced")
            .with_extra("cachedContent", json!("123")),
    ] {
        let mut server = Server::new_async().await;
        let name = format!("{PARENT}/cachedContents/123");
        let body = json!({"contents": contents, "cachedContent": name});
        let mock = generate(&mut server, "gemini-3.8-flash", body, answer()).await;
        let request = without_config(request);
        client(&server).await.generate_content("gemini-3.8-flash", &request).await.unwrap();
        mock.assert_async().await;
    }
}

#[tokio::test]
async fn model_rules_apply_to_overrides_too() {
    let contents = json!([{"role": "user", "parts": [{"text": "Hi"}]}]);
    let config = json!({"temperature": 0.3, "candidateCount": 1, "maxOutputTokens": 9});
    for request in [
        GenerateContentRequest::new("Hi").with_extra("generationConfig", config),
        GenerateContentRequest::new("Hi").with_generation_config(
            GenerationConfig { max_output_tokens: Some(9), ..GenerationConfig::model_defaults() }
                .with_extra("temperature", json!(0.3)),
        ),
    ] {
        let mut server = Server::new_async().await;
        let body = json!({"contents": contents, "generationConfig": {"maxOutputTokens": 9}});
        let mock = generate(&mut server, "gemini-3.8-flash", body, answer()).await;
        client(&server).await.generate_content("gemini-3.8-flash", &request).await.unwrap();
        mock.assert_async().await;
    }
    let request = GenerateContentRequest::new("Hi")
        .with_generation_config(GenerationConfig::default().with_extra("candidateCount", json!(2)));
    let server = Server::new_async().await;
    let client = client(&server).await;
    client.generate_content("gemini-3.8-flash", &request).await.unwrap_err();
}

#[tokio::test]
async fn model_rules_apply_next_to_unfamiliar_options() {
    let resolution = "MEDIA_RESOLUTION_NEW";
    let options = |count: Value| json!({"candidateCount": count, "temperature": 0.3, "mediaResolution": resolution});
    let mut server = Server::new_async().await;
    let body = json!({
        "contents": [{"role": "user", "parts": [{"text": "Hi"}]}],
        "generationConfig": {"mediaResolution": resolution}
    });
    let mock = generate(&mut server, "gemini-3.8-flash", body, answer()).await;
    let client = client(&server).await;
    let send = async |count: Value| {
        let request =
            GenerateContentRequest::new("Hi").with_extra("generationConfig", options(count));
        client.generate_content("gemini-3.8-flash", &request).await
    };
    send(json!(1)).await.unwrap();
    for count in [json!(2), json!("2")] {
        let error = send(count).await.unwrap_err();
        assert!(error.to_string().contains("only returns one candidate"), "{error}");
    }
    mock.assert_async().await;
}

#[tokio::test]
async fn a_null_override_takes_a_typed_value_away() {
    let mut server = Server::new_async().await;
    let contents = json!([{"role": "user", "parts": [{"text": "Hi"}]}]);
    let two = GenerationConfig { candidate_count: Some(2), ..GenerationConfig::default() };
    let null = || Value::Null;
    let nulls = json!({"contents": contents, "generationConfig": null, "tools": null});
    let count_null = json!({"contents": contents, "generationConfig": {}, "tools": null});
    let new = || GenerateContentRequest::new("Hi").with_tools(vec![Tool::google_search()]);
    for (request, body) in [
        (new().with_generation_config(two.clone()).with_extra("generationConfig", null()), nulls),
        (
            new().with_generation_config(
                GenerationConfig { candidate_count: Some(2), ..GenerationConfig::model_defaults() }
                    .with_extra("candidateCount", null()),
            ),
            count_null,
        ),
    ] {
        let mock = generate(&mut server, "gemini-3.8-flash", body, answer()).await;
        let request = request.with_extra("tools", null());
        client(&server).await.generate_content("gemini-3.8-flash", &request).await.unwrap();
        mock.assert_async().await;
    }
}

#[tokio::test]
async fn function_calls_need_a_list_of_tools_after_overrides() {
    let mut server = Server::new_async().await;
    let none = server.mock("POST", Matcher::Any).expect(0).create_async().await;
    let client = client(&server).await;
    for tools in [
        Value::Null,
        json!([]),
        json!({}),
        json!("add"),
        json!([null]),
        json!(["add"]),
        json!([{}]),
        json!([{"functionDeclarations": []}]),
        json!([{"functionDeclarations": [null]}]),
        json!([{"function_declarations": [null]}]),
        json!([{"functionDeclarations": ["add"]}]),
        json!([{"functionDeclarations": [{}]}]),
        json!([{"functionDeclarations": [{"name": " "}]}]),
        json!([{"functionDeclarations": [{"name": "add"}, null]}]),
        json!([{"functionDeclarations": {"name": "add"}}]),
        json!([{"functionDeclarations": [null], "googleSearch": {}}]),
        json!([{"googleSearch": null}]),
        json!([{"googleSearch": true}]),
        json!([{"newTool": [null]}]),
        json!([{"googleSearch": [{}]}]),
        json!([{"google_search": [{}]}]),
        json!([{"googleSearch": [{}], "newTool": {}}]),
        json!([{"googleSearch": {}, "newTool": [null]}]),
        json!([{"googleSearch": {}, "newTool": true}]),
        json!([{"": {}}]),
        json!([{"   ": {}}]),
        json!([{"new tool": {}}]),
        json!([{"googleSearch": {}, " ": null}]),
        json!([{"googleSearch": {}}, null]),
    ] {
        let request = GenerateContentRequest::new("Hi")
            .with_tools(vec![Tool::google_search()])
            .with_extra("tools", tools);
        let error = client.generate_with_functions("gemini-3.8-flash", &request).await.unwrap_err();
        assert!(error.to_string().contains("No tools defined"), "{error}");
    }
    none.assert_async().await;
}

#[tokio::test]
async fn function_calls_send_well_formed_tools_as_they_are() {
    let mut server = Server::new_async().await;
    let client = client(&server).await;
    // This includes tools and options that only have a JSON form.
    for tools in [
        json!([{"newTool": {}}]),
        json!([{"newTool": [{}]}]),
        json!([{"new_tool_2": {}}]),
        json!([{"googleSearch": {}}]),
        json!([{"googleSearch": {}, "newTool": [{}]}]),
        json!([{"google_search": {}}, {"urlContext": {"newOption": 1}}]),
        json!([{"newTool": {}, "functionDeclarations": null}]),
        json!([{"functionDeclarations": [{"name": "add", "newField": 1}]}]),
    ] {
        let contents = json!([{"role": "user", "parts": [{"text": "Hi"}]}]);
        let body = json!({"contents": contents, "tools": tools});
        let mock = generate(&mut server, "gemini-3.8-flash", body, answer()).await;
        let request = without_config(GenerateContentRequest::new("Hi")).with_extra("tools", tools);
        client.generate_with_functions("gemini-3.8-flash", &request).await.unwrap();
        mock.assert_async().await;
    }
}

/// A known tool that is a list instead of an object is refused, whichever it is.
#[tokio::test]
async fn every_known_tool_needs_its_shape() {
    let mut server = Server::new_async().await;
    let none = server.mock("POST", Matcher::Any).expect(0).create_async().await;
    let client = client(&server).await;
    for name in [
        "codeExecution",
        "computerUse",
        "enterpriseWebSearch",
        "exaAiSearch",
        "googleMaps",
        "googleSearch",
        "googleSearchRetrieval",
        "parallelAiSearch",
        "retrieval",
        "urlContext",
    ] {
        let tools = json!([{name: [{}]}]);
        let request = GenerateContentRequest::new("Hi").with_extra("tools", tools);
        client.generate_with_functions("gemini-3.8-flash", &request).await.unwrap_err();
    }
    none.assert_async().await;
}

#[test]
fn debug_output_shows_only_the_names_of_overrides() {
    const KEY: &str = "synthetic-value-for-tests";
    let tools = json!([{"newSearch": {"key": KEY}}, {"exaAiSearch": {"apiKey": KEY}}]);
    let request = GenerateContentRequest::new("Hi")
        .with_generation_config(GenerationConfig::default().with_extra("newOption", json!(KEY)))
        .with_extra("tools", tools.clone());
    let count = CountTokensRequest::from(&request);
    assert_eq!(serde_json::to_value(&count).unwrap()["tools"], tools);
    let raw = CountTokensRequest {
        extra: [("tools".to_string(), tools.clone())].into(),
        ..CountTokensRequest::new("Hi")
    };
    let claude = MessageRequest::new().with_param("tools", tools);
    for debug in [
        format!("{request:?}"),
        format!("{request:#?}"),
        format!("{count:?}"),
        format!("{raw:?}"),
        format!("{claude:?}"),
    ] {
        assert!(debug.contains("tools") && !debug.contains(KEY), "{debug}");
    }
}

#[tokio::test]
async fn token_counts_include_overrides() {
    let mut server = Server::new_async().await;
    let contents = json!([{"role": "user", "parts": [{"text": "A longer question"}]}]);
    // The option is not known, so the tool only has a JSON form.
    let tools = json!([{"googleSearch": {"newOption": true}}]);
    let count = post(
        &mut server,
        &format!("/v1/{PARENT}/publishers/google/models/gemini-3.8-flash:countTokens"),
        json!({"contents": contents, "tools": tools}),
        &json!({"totalTokens": 7}),
    )
    .await;
    let request = without_config(GenerateContentRequest::new("Hi"))
        .with_tools(vec![Tool::google_search()])
        .with_extra("contents", contents)
        .with_extra("tools", tools)
        .with_extra("labels", json!({"team": "a"}));
    let client = client(&server).await;
    let reply = client.count_request_tokens("gemini-3.8-flash", &request).await.unwrap();
    assert_eq!(reply.total_tokens, 7);
    count.assert_async().await;
}

#[tokio::test]
async fn claude_requests_send_their_overrides() {
    let mut server = Server::new_async().await;
    let document = json!({"type": "document", "source": {"type": "text", "media_type": "text/plain", "data": "A"}});
    let mut cited = document.clone();
    cited["citations"] = json!({"enabled": true});
    let messages = |document: Value| json!([{"role": "user", "content": [document]}]);
    let choice = json!({"type": "auto", "disable_parallel_tool_use": true});
    let mock = server
        .mock(
            "POST",
            format!("/v1/{PARENT}/publishers/anthropic/models/claude-opus-5-5:rawPredict").as_str(),
        )
        .match_header("anthropic-beta", "sample-beta")
        .match_body(mockito::Matcher::Json(json!({
            "anthropic_version": "vertex-2023-10-16",
            "max_tokens": 20,
            "messages": messages(cited),
            "tool_choice": choice
        })))
        .with_body(
            json!({"id": "1", "type": "message", "role": "assistant", "content": []}).to_string(),
        )
        .create_async()
        .await;
    let mut request = MessageRequest::new()
        .max_tokens(10)
        .with_param("max_tokens", json!(20))
        .with_param("messages", messages(document))
        .with_param("beta", json!(["sample-beta"]))
        .with_param("citations", json!(CitationsConfig::enabled()))
        .with_param("tool_choice", choice);
    request.tool_choice = Some(ToolChoice::Any);
    client(&server).await.claude_message("claude-opus-5-5", &request).await.unwrap();
    mock.assert_async().await;
}
