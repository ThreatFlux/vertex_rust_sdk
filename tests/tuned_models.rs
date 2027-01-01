//! Calls to a tuned model by the name of the endpoint that serves it.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

mod common;

use common::{client, post};
use futures_util::StreamExt;
use mockito::{Matcher, Server};
use serde_json::json;
use threatflux_vertex_rust_sdk::{
    CachedContent, CountTokensRequest, GenerateContentRequest, GenerationConfig,
};

const PARENT: &str = "projects/987654/locations/europe-west4";
const ENDPOINT: &str = "projects/987654/locations/europe-west4/endpoints/1234567890";

#[tokio::test]
async fn generates_streams_and_counts_on_the_endpoint() {
    let mut server = Server::new_async().await;
    let reply = json!({"candidates": [
        {"content": {"role": "model", "parts": [{"text": "Positive"}]}, "finishReason": "STOP"}
    ]});
    let contents = json!([{"role": "user", "parts": [{"text": "I love it"}]}]);
    // Bare cache IDs belong to the endpoint's project and location.
    let body = json!({
        "contents": contents,
        "generationConfig": {"temperature": 0.0},
        "cachedContent": format!("{PARENT}/cachedContents/77")
    });
    let generate =
        post(&mut server, &format!("/v1/{ENDPOINT}:generateContent"), body.clone(), &reply).await;
    let stream = server
        .mock("POST", format!("/v1/{ENDPOINT}:streamGenerateContent?alt=sse").as_str())
        .match_body(Matcher::Json(body))
        .with_header("content-type", "text/event-stream")
        .with_body(format!("data: {reply}\n\n"))
        .create_async()
        .await;
    let count = post(
        &mut server,
        &format!("/v1/{ENDPOINT}:countTokens"),
        json!({"contents": contents}),
        &json!({"totalTokens": 3}),
    )
    .await;

    let client = client(&server).await;
    let request = GenerateContentRequest::new("I love it")
        .with_generation_config(GenerationConfig {
            temperature: Some(0.0),
            top_p: None,
            top_k: None,
            max_output_tokens: None,
            candidate_count: None,
            ..GenerationConfig::default()
        })
        .with_cached_content("77");
    let response = client.generate_content(ENDPOINT, &request).await.unwrap();
    assert_eq!(response.text().as_deref(), Some("Positive"));
    let mut chunks = client.stream_generate_content(ENDPOINT, &request).await.unwrap();
    assert_eq!(chunks.next().await.unwrap().unwrap().text().as_deref(), Some("Positive"));
    let count_request = CountTokensRequest::new("I love it");
    assert_eq!(client.count_tokens(ENDPOINT, &count_request).await.unwrap().total_tokens, 3);
    for mock in [generate, stream, count] {
        mock.assert_async().await;
    }
}

#[tokio::test]
async fn a_cache_is_created_beside_the_endpoint() {
    let mut server = Server::new_async().await;
    let name = format!("{PARENT}/cachedContents/77");
    let create = post(
        &mut server,
        &format!("/v1/{PARENT}/cachedContents"),
        json!({
            "model": ENDPOINT,
            "contents": [{"role": "user", "parts": [{"text": "A long guide"}]}],
            "ttl": "3600s"
        }),
        &json!({"name": name, "model": ENDPOINT}),
    )
    .await;
    let content = CachedContent::from_text("A long guide").with_model(ENDPOINT);
    let cache = client(&server).await.cache().create_cache(content).await.unwrap();
    assert_eq!(cache.name, Some(name));
    create.assert_async().await;
}

#[tokio::test]
async fn a_registry_name_is_refused_before_sending() {
    let server = Server::new_async().await;
    let error = client(&server)
        .await
        .generate_content(&format!("{PARENT}/models/42@1"), &GenerateContentRequest::new("Hi"))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("endpoints"), "{error}");
}
