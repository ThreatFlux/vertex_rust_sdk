//! Token counting requests and replies, as the Vertex AI reference shows them.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

mod common;

use common::{client, post};
use mockito::Server;
use serde_json::json;
use threatflux_vertex_rust_sdk::{Content, GenerateContentRequest, Tool, VertexError};

const MODEL: &str =
    "/v1/projects/test-project/locations/global/publishers/google/models/gemini-3.8-flash";

#[tokio::test]
async fn counts_everything_that_a_generation_request_sends() {
    let mut server = Server::new_async().await;
    let count = post(
        &mut server,
        &format!("{MODEL}:countTokens"),
        json!({
            "contents": [{"role": "user", "parts": [{"text": "Hello"}]}],
            "systemInstruction": {"role": "system", "parts": [{"text": "Be brief"}]},
            "tools": [{"googleSearch": {}}],
            "generationConfig": {"maxOutputTokens": 2048}
        }),
        &json!({
            "totalTokens": 31, "totalBillableCharacters": 96,
            "promptTokensDetails": [{"modality": "TEXT", "tokenCount": 31}]
        }),
    )
    .await;
    let request = GenerateContentRequest::new("Hello")
        .with_system_text("Be brief")
        .with_tool(Tool::google_search())
        .with_cached_content("not-countable");
    let client = client(&server).await;
    let response = client.count_request_tokens("gemini-3.8-flash", &request).await.unwrap();
    assert_eq!(response.total_tokens, 31);
    assert_eq!(response.total_billable_characters, Some(96));
    assert_eq!(response.prompt_tokens_details[0].token_count, 31);
    count.assert_async().await;
}

#[tokio::test]
async fn lists_the_tokens_of_a_text() {
    let mut server = Server::new_async().await;
    let compute = post(
        &mut server,
        &format!("{MODEL}:computeTokens"),
        json!({"contents": [{"role": "user", "parts": [{"text": "Hello World."}]}]}),
        &json!({"tokensInfo": [{
            "tokens": ["SGVsbG8=", "IFdvcmxk", "Lg=="], "tokenIds": ["4521", "3855", "236761"],
            "role": "user"
        }]}),
    )
    .await;
    let response = client(&server)
        .await
        .compute_tokens("gemini-3.8-flash", &[Content::user_text("Hello World.")])
        .await
        .unwrap();
    assert_eq!(response.tokens_info[0].token_ids, [4521, 3855, 236_761]);
    assert_eq!(response.tokens_info[0].role.as_deref(), Some("user"));
    compute.assert_async().await;
}

#[tokio::test]
async fn a_failed_count_is_an_error_and_not_zero() {
    let mut server = Server::new_async().await;
    let mock = server
        .mock("POST", format!("{MODEL}:countTokens").as_str())
        .with_status(400)
        .with_body(r#"{"error": {"code": 400, "message": "Bad", "status": "INVALID_ARGUMENT"}}"#)
        .create_async()
        .await;
    let error =
        client(&server).await.count_text_tokens("gemini-3.8-flash", "Hello").await.unwrap_err();
    assert!(matches!(error, VertexError::Api { .. }), "{error:?}");
    assert!(error.to_string().contains("Bad"));
    mock.assert_async().await;
}
