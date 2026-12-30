//! Interactions API streaming, as the Vertex AI reference shows it.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

mod common;

use common::{client, post, TestAuth};
use futures_util::{StreamExt, TryStreamExt};
use mockito::{Matcher, Server};
use serde_json::{json, Value};
use threatflux_vertex_rust_sdk::{config::Config, VertexClient};

const PATH: &str = "/v1beta1/projects/test-project/locations/global/interactions";

const EVENTS: &str = r#"event: interaction.created
data: {"event_type":"interaction.created","event_id":"e1","interaction":{"id":"i 1","status":"in_progress"}}

event: step.delta
data:

data: {"event_type":"step.delta","event_id":"e2","index":0,"delta":{"type":"text","text":"Hé"}}

event: interaction.completed
data: {"event_type":"interaction.completed","event_id":"e3","interaction":{"id":"i 1","status":"completed"}}

data: [DONE]

"#;

#[tokio::test]
async fn streams_a_new_interaction_and_resumes_it() {
    let mut server = Server::new_async().await;
    let create = server
        .mock("POST", PATH)
        .match_header("authorization", "Bearer test-token")
        .match_body(Matcher::Json(
            json!({"model": "gemini-3.8-flash", "input": "Hi", "stream": true}),
        ))
        .with_header("content-type", "text/event-stream")
        .with_body(EVENTS)
        .create_async()
        .await;
    let resume = server
        .mock("GET", format!("{PATH}/i%201?stream=true&last_event_id=e2%2B").as_str())
        .with_header("content-type", "text/event-stream")
        .with_body(
            EVENTS
                .split_once("e2\"")
                .map_or("", |(_, rest)| rest.split_once("\n\n").map_or("", |(_, rest)| rest)),
        )
        .create_async()
        .await;

    let client = client(&server).await;
    let request = json!({"model": "gemini-3.8-flash", "input": "Hi"});
    let events: Vec<Value> =
        client.create_interaction_stream(&request).await.unwrap().try_collect().await.unwrap();
    let kinds: Vec<_> = events.iter().map(|event| event["event_type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["interaction.created", "step.delta", "interaction.completed"]);
    assert_eq!(events[1]["delta"]["text"], "Hé");

    let id = events[0]["interaction"]["id"].as_str().unwrap();
    let rest: Vec<Value> =
        client.stream_interaction(id, Some("e2+")).await.unwrap().try_collect().await.unwrap();
    assert_eq!(rest.len(), 1);
    assert_eq!(rest[0]["interaction"]["status"], "completed");
    create.assert_async().await;
    resume.assert_async().await;
}

#[tokio::test]
async fn cancels_and_deletes_an_interaction() {
    let mut server = Server::new_async().await;
    let cancel = post(
        &mut server,
        &format!("{PATH}/i1/cancel"),
        json!({}),
        &json!({"id": "i1", "status": "cancelled"}),
    )
    .await;
    let delete = server
        .mock("DELETE", format!("{PATH}/i1").as_str())
        .match_header("authorization", "Bearer test-token")
        .with_body("{}")
        .create_async()
        .await;
    let missing = server
        .mock("DELETE", format!("{PATH}/i2").as_str())
        .with_status(404)
        .with_body(
            r#"{"error": {"code": 404, "message": "No such interaction", "status": "NOT_FOUND"}}"#,
        )
        .create_async()
        .await;
    let client = client(&server).await;
    assert_eq!(client.cancel_interaction("i1").await.unwrap()["status"], "cancelled");
    client.delete_interaction("i1").await.unwrap();
    let error = client.delete_interaction("i2").await.unwrap_err();
    assert!(error.to_string().contains("No such interaction"));
    assert!(client.cancel_interaction("..").await.is_err());
    for mock in [cancel, delete, missing] {
        mock.assert_async().await;
    }
}

#[tokio::test]
async fn interactions_stay_in_the_configured_location() {
    let mut server = Server::new_async().await;
    let path = PATH.replace("global", "eu");
    let model = "projects/test-project/locations/eu/publishers/google/models/gemini-3.8-flash";
    let create = server
        .mock("POST", path.as_str())
        .match_body(Matcher::PartialJson(json!({"model": model})))
        .with_body("{}")
        .expect(2)
        .create_async()
        .await;
    let elsewhere = server.mock("POST", PATH).expect(0).create_async().await;
    let config = Config {
        project_id: "test-project".into(),
        base_url_override: Some(server.url()),
        publisher_locations: [("google".to_string(), "eu".to_string())].into(),
        ..Config::default()
    };
    let in_eu =
        VertexClient::with_config_and_auth_provider(config, Box::new(TestAuth)).await.unwrap();
    let in_global = client(&server).await;
    for name in [model.to_string(), format!(" {model}\n")] {
        let request = json!({"model": name, "input": "Hi"});
        in_eu.create_interaction(&request).await.unwrap();
        // Without that setting, interactions run in `global`.
        let error = in_global.create_interaction(&request).await.unwrap_err();
        assert!(error.to_string().contains("run in global"), "{error}");
        let error = in_global.create_interaction_stream(&request).await.err().unwrap();
        assert!(error.to_string().contains("run in global"), "{error}");
        let request = json!({"model": name.replace("test-project", "other"), "input": "Hi"});
        let error = in_eu.create_interaction(&request).await.unwrap_err();
        assert!(error.to_string().contains("names other"), "{error}");
    }
    for id in ["..\n", "\t", ""] {
        assert!(in_eu.delete_interaction(id).await.is_err(), "{id:?}");
    }
    create.assert_async().await;
    elsewhere.assert_async().await;
}

#[tokio::test]
async fn json_events_with_mixed_line_endings_arrive_separately() {
    let mut server = Server::new_async().await;
    let create = server
        .mock("POST", PATH)
        .with_chunked_body(|writer| {
            // One CRLF is split between two chunks.
            for chunk in ["data: {\"n\":1}\n\r", "\ndata: {\"n\":2}\r\n\r", "\ndata: {\"n\":3}\r\r"]
            {
                writer.write_all(chunk.as_bytes())?;
                writer.flush()?;
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Ok(())
        })
        .create_async()
        .await;
    let request = json!({"model": "gemini-3.8-flash", "input": "Hi"});
    let client = client(&server).await;
    let events: Vec<Value> =
        client.create_interaction_stream(&request).await.unwrap().try_collect().await.unwrap();
    assert_eq!(events, [json!({"n": 1}), json!({"n": 2}), json!({"n": 3})]);
    create.assert_async().await;
}

#[tokio::test]
async fn a_json_null_does_not_end_the_stream() {
    let mut server = Server::new_async().await;
    let body = "data: null\n\ndata: {\"n\":1}\n\ndata: [DONE]\n\ndata: {\"n\":2}\n\n";
    let chat = "/v1/projects/test-project/locations/global/endpoints/openapi/chat/completions";
    let interaction = server.mock("POST", PATH).with_body(body).create_async().await;
    let completion = server.mock("POST", chat).with_body(body).create_async().await;
    let client = client(&server).await;
    let request = json!({"model": "google/gemma-4-26b-a4b-it-maas"});
    let expected = [Value::Null, json!({"n": 1})];
    let events: Vec<Value> =
        client.create_interaction_stream(&request).await.unwrap().try_collect().await.unwrap();
    assert_eq!(events, expected);
    let chunks: Vec<Value> =
        client.stream_chat_completions(&request).await.unwrap().try_collect().await.unwrap();
    assert_eq!(chunks, expected);
    interaction.assert_async().await;
    completion.assert_async().await;
}

#[tokio::test]
async fn an_event_that_is_not_json_does_not_end_the_stream() {
    let mut server = Server::new_async().await;
    let body = "data: {\"n\":1}\n\ndata: {oops\n\ndata: {\"n\":2}\n\ndata: [DONE]\n\n";
    let create = server.mock("POST", PATH).with_body(body).create_async().await;
    let client = client(&server).await;
    let request = json!({"model": "gemini-3.8-flash", "input": "Hi"});
    let events: Vec<_> =
        client.create_interaction_stream(&request).await.unwrap().collect::<Vec<_>>().await;
    assert_eq!(events.len(), 3);
    assert_eq!(events[0].as_ref().unwrap(), &json!({"n": 1}));
    assert!(events[1].is_err());
    assert_eq!(events[2].as_ref().unwrap(), &json!({"n": 2}));
    create.assert_async().await;
}

/// Moving the unread bytes for every blank line would take minutes here.
#[tokio::test]
async fn a_long_run_of_blank_lines_does_not_hide_or_delay_events() {
    let mut server = Server::new_async().await;
    let create = server
        .mock("POST", PATH)
        .with_chunked_body(|writer| {
            writer.write_all(&b"\n".repeat(4 << 20))?;
            writer.write_all(b"data: null\r\n\r")?;
            writer.flush()?;
            std::thread::sleep(std::time::Duration::from_millis(20));
            writer.write_all(b"\ndata: {\"n\":1}\n\n")?;
            writer.write_all(&b"\r\n".repeat(2 << 20))?;
            writer.write_all(b"data: {\"n\":2}\n\n")
        })
        .create_async()
        .await;
    let client = client(&server).await;
    let request = json!({"model": "gemini-3.8-flash", "input": "Hi"});
    let events: Vec<Value> =
        client.create_interaction_stream(&request).await.unwrap().try_collect().await.unwrap();
    assert_eq!(events, [Value::Null, json!({"n": 1}), json!({"n": 2})]);
    create.assert_async().await;
}
