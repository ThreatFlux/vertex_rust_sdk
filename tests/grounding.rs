//! Google Search grounding, as the Vertex AI reference shows it.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

mod common;

use common::{client, post};
use futures_util::StreamExt;
use mockito::Server;
use serde_json::json;
use threatflux_vertex_rust_sdk::{GenerateContentRequest, GenerateContentResponse};

const MODEL: &str =
    "/v1/projects/test-project/locations/global/publishers/google/models/gemini-3.8-flash";

fn grounded_reply() -> serde_json::Value {
    json!({
        "candidates": [{
            "content": {"role": "model", "parts": [{"text": "Spain won Euro 2024."}]},
            "finishReason": "STOP",
            "groundingMetadata": {
                "webSearchQueries": ["euro 2024 winner"],
                "searchEntryPoint": {"renderedContent": "<div></div>"},
                "groundingChunks": [
                    {"web": {"uri": "https://example.com/euro", "title": "example.com", "domain": "example.com"}},
                    {"retrievedContext": {"uri": "gs://bucket/doc.pdf", "title": "Doc", "text": "Spain won"}},
                    {"maps": {"uri": "https://maps.google.com/?cid=1", "title": "Stadium", "placeId": "places/1"}},
                    {"image": {"sourceUri": "https://example.com/page", "imageUri": "https://example.com/a.png", "title": "Cup"}}
                ],
                "groundingSupports": [{
                    "segment": {"endIndex": 20, "text": "Spain won Euro 2024."},
                    "groundingChunkIndices": [0, 1],
                    "confidenceScores": [0.98, 0.5]
                }],
                "retrievalMetadata": {"googleSearchDynamicRetrievalScore": 0.9}
            }
        }]
    })
}

#[tokio::test]
async fn search_sends_the_current_tool_and_reads_the_candidate_sources() {
    let mut server = Server::new_async().await;
    let body = json!({
        "contents": [{"role": "user", "parts": [{"text": "Who won Euro 2024?"}]}],
        "generationConfig": {"maxOutputTokens": 2048},
        "tools": [{"googleSearch": {}}]
    });
    let mock =
        post(&mut server, &format!("{MODEL}:generateContent"), body, &grounded_reply()).await;
    let stream = server
        .mock("POST", format!("{MODEL}:streamGenerateContent?alt=sse").as_str())
        .with_header("content-type", "text/event-stream")
        .with_body(format!("data: {}\n\n", grounded_reply()))
        .create_async()
        .await;

    let client = client(&server).await;
    let request = GenerateContentRequest::new("Who won Euro 2024?").with_google_search();
    let response = client.generate_content("gemini-3.8-flash", &request).await.unwrap();
    assert!(response.has_grounding());
    assert_eq!(response.web_search_queries(), ["euro 2024 winner"]);

    let chunks = response.grounding_chunks();
    let sources: Vec<_> =
        chunks.iter().map(|chunk| (chunk.uri.as_deref(), chunk.title.as_deref())).collect();
    assert_eq!(
        sources,
        [
            (Some("https://example.com/euro"), Some("example.com")),
            (Some("gs://bucket/doc.pdf"), Some("Doc")),
            (Some("https://maps.google.com/?cid=1"), Some("Stadium")),
            (Some("https://example.com/page"), Some("Cup")),
        ]
    );
    assert_eq!(chunks[1].content.as_deref(), Some("Spain won"));
    assert_eq!(chunks[0].web.as_ref().unwrap().domain.as_deref(), Some("example.com"));

    let support = response.grounding_supports()[0];
    assert_eq!(support.confidence_score, Some(0.98));
    assert_eq!(support.confidence_scores.as_deref(), Some(&[0.98, 0.5][..]));
    assert_eq!((support.start_index, support.end_index), (Some(0), Some(20)));
    assert_eq!(support.text.as_deref(), Some("Spain won Euro 2024."));

    // Reading back what was written keeps the same sources.
    let copy: GenerateContentResponse =
        serde_json::from_value(serde_json::to_value(&response).unwrap()).unwrap();
    assert_eq!(copy.grounding_chunks()[0].uri, chunks[0].uri);

    let mut chunks = client.stream_generate_content("gemini-3.8-flash", &request).await.unwrap();
    let chunk = chunks.next().await.unwrap().unwrap();
    assert_eq!(chunk.grounding_chunks().len(), 4);
    mock.assert_async().await;
    stream.assert_async().await;
}

#[test]
fn sources_belong_to_the_answer_that_text_returns() {
    let mut reply = grounded_reply();
    let plain = json!({
        "index": 0,
        "content": {"role": "model", "parts": [{"text": "I do not know."}]},
        "finishReason": "STOP"
    });
    let grounded = reply["candidates"][0].take();
    reply["candidates"] = json!([plain, grounded]);

    let response: GenerateContentResponse = serde_json::from_value(reply).unwrap();
    assert_eq!(response.text().as_deref(), Some("I do not know."));
    assert!(!response.has_grounding());
    assert!(response.candidates[1].grounding_metadata.is_some());
}
