//! Shared helpers for tests that check payloads against a mock server.
#![allow(dead_code, reason = "Each test crate uses a part of this module")]

use mockito::{Matcher, Mock, ServerGuard};
use serde_json::Value;
use threatflux_vertex_rust_sdk::{config::Config, AuthProvider, VertexClient};

pub struct TestAuth;

#[async_trait::async_trait]
impl AuthProvider for TestAuth {
    async fn get_token(&self) -> anyhow::Result<String> {
        Ok("test-token".to_string())
    }

    async fn refresh_if_needed(&self) -> anyhow::Result<()> {
        Ok(())
    }
}

/// A client in us-central1 that sends every request to the mock server.
pub async fn client(server: &ServerGuard) -> VertexClient {
    let config = Config {
        project_id: "test-project".to_string(),
        base_url_override: Some(server.url()),
        timeout_secs: 5,
        max_retries: 0,
        ..Config::default()
    };
    VertexClient::with_config_and_auth_provider(config, Box::new(TestAuth)).await.unwrap()
}

/// Expect one authenticated request with exactly this JSON body.
pub async fn post(server: &mut ServerGuard, path: &str, body: Value, reply: &Value) -> Mock {
    server
        .mock("POST", path)
        .match_header("authorization", "Bearer test-token")
        .match_body(Matcher::Json(body))
        .with_header("content-type", "application/json")
        .with_body(reply.to_string())
        .create_async()
        .await
}

/// Expect one authenticated GET request.
pub async fn get(server: &mut ServerGuard, path_and_query: &str, reply: &Value) -> Mock {
    server
        .mock("GET", path_and_query)
        .match_header("authorization", "Bearer test-token")
        .with_header("content-type", "application/json")
        .with_body(reply.to_string())
        .create_async()
        .await
}
