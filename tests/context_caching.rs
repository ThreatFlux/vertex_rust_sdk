//! Context caching requests and replies, as the Vertex AI reference shows them.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

mod common;

use common::{client, get, post, TestAuth};
use mockito::{Matcher, Server};
use serde_json::json;
use threatflux_vertex_rust_sdk::{
    cache::{CachedContent, UpdateCachedContentRequest},
    config::Config,
    GenerateContentRequest, VertexClient,
};

const PARENT: &str = "projects/test-project/locations/global";
const MODEL: &str =
    "projects/test-project/locations/global/publishers/google/models/gemini-3.8-flash";

fn cache_resource(name: &str) -> serde_json::Value {
    json!({
        "name": name, "model": MODEL,
        "createTime": "2026-12-29T01:30:47.123456Z",
        "updateTime": "2026-12-29T01:30:47.123456Z",
        "expireTime": "2026-12-29T02:30:47.123456Z",
        "usageMetadata": {"totalTokenCount": 43130}
    })
}

#[tokio::test]
async fn a_new_cache_is_created_for_its_model_and_read_by_name() {
    let mut server = Server::new_async().await;
    let name = format!("{PARENT}/cachedContents/456");
    let resource = cache_resource(&name);
    let create = post(
        &mut server,
        &format!("/v1/{PARENT}/cachedContents"),
        json!({
            "model": MODEL,
            "contents": [{"role": "user", "parts": [{"text": "A long guide"}]}],
            "systemInstruction": {"role": "system", "parts": [{"text": "Use the guide"}]},
            "encryptionSpec": {"kmsKeyName": "projects/p/locations/l/keyRings/r/cryptoKeys/k"},
            "ttl": "7200s"
        }),
        &resource,
    )
    .await;
    let read = get(&mut server, &format!("/v1/{name}"), &resource).await;
    let generate = post(
        &mut server,
        &format!("/v1/{MODEL}:generateContent"),
        json!({"contents": [{"role": "user", "parts": [{"text": "What is ownership?"}]}], "generationConfig": {"maxOutputTokens": 2048}, "cachedContent": name}),
        &json!({"candidates": [{"content": {"role": "model", "parts": [{"text": "One owner"}]}}]}),
    )
    .await
    .expect(2);

    let client = client(&server).await;
    let content = CachedContent::from_text("A long guide")
        .with_model("gemini-3.8-flash")
        .with_system_text("Use the guide")
        .with_kms_key("projects/p/locations/l/keyRings/r/cryptoKeys/k")
        .with_ttl_hours(2);
    let cache = client.cache().create_cache(content).await.unwrap();
    assert_eq!(cache.model.as_deref(), Some(MODEL));
    assert_eq!(cache.usage_metadata.as_ref().unwrap().total_token_count, 43_130);
    client.cache().get_cache(cache.name.as_deref().unwrap()).await.unwrap();

    // Both the full name and the bare ID reach the service as the full name.
    for reference in [cache.name.clone().unwrap(), cache.cache_id().unwrap()] {
        let request =
            GenerateContentRequest::new("What is ownership?").with_cached_content(reference);
        client.generate_content("gemini-3.8-flash", &request).await.unwrap();
    }
    for mock in [create, read, generate] {
        mock.assert_async().await;
    }
}

#[tokio::test]
async fn a_cache_without_a_model_is_refused_before_sending() {
    let server = Server::new_async().await;
    let error = client(&server)
        .await
        .cache()
        .create_cache(CachedContent::from_text("A long guide"))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("with_model"), "{error}");
}

#[tokio::test]
async fn lists_encode_page_tokens_and_updates_name_the_changed_field() {
    let mut server = Server::new_async().await;
    let list = server
        .mock("GET", format!("/v1/{PARENT}/cachedContents").as_str())
        .match_query(Matcher::Exact("pageSize=5&pageToken=a%2Bb%3D%26c".into()))
        .with_body("{}")
        .create_async()
        .await;
    let update = server
        .mock("PATCH", "/v1/projects/test-project/locations/us-central1/cachedContents/456")
        .match_query(Matcher::Exact("updateMask=expireTime".into()))
        .match_body(Matcher::Json(json!({"expireTime": "2027-01-01T00:00:00Z"})))
        .with_body(json!({"name": "456"}).to_string())
        .create_async()
        .await;

    let client = client(&server).await;
    let page = client.cache().list_caches_in("global", Some(5), Some("a+b=&c")).await.unwrap();
    assert!(page.cached_contents.is_empty());
    let expiry = "2027-01-01T00:00:00Z".parse().unwrap();
    client
        .cache()
        .update_cache_ttl("456", UpdateCachedContentRequest::with_expire_time(expiry))
        .await
        .unwrap();
    for path in ["projects/p/locations/l/models/1", "../../other", "id?alt=sse"] {
        assert!(client.cache().get_cache(path).await.is_err(), "{path}");
    }
    list.assert_async().await;
    update.assert_async().await;
}

#[tokio::test]
async fn a_full_model_name_decides_where_its_cache_goes() {
    let mut server = Server::new_async().await;
    let parent = "projects/other-project/locations/europe-west4";
    let model = format!("{parent}/publishers/google/models/gemini-3.8-flash");
    let name = format!("{parent}/cachedContents/456");
    let create = post(
        &mut server,
        &format!("/v1/{parent}/cachedContents"),
        json!({
            "model": model,
            "contents": [{"role": "user", "parts": [{"text": "A long guide"}]}],
            "ttl": "3600s"
        }),
        &json!({"name": name, "model": model}),
    )
    .await;
    // After a timeout, the cache can be found where the request went.
    let list = get(
        &mut server,
        &format!("/v1/{parent}/cachedContents?pageSize=5&pageToken=a%2Bb"),
        &json!({"cachedContents": [{"name": name}]}),
    )
    .await;
    // A bare ID in a request for the same model means the same place.
    let generate = post(
        &mut server,
        &format!("/v1/{model}:generateContent"),
        json!({"contents": [{"role": "user", "parts": [{"text": "Hi"}]}], "generationConfig": {"maxOutputTokens": 2048}, "cachedContent": name}),
        &json!({"candidates": [{"content": {"role": "model", "parts": [{"text": "Hi"}]}}]}),
    )
    .await;

    // The client itself is set up for another project and `us-central1`.
    let client = client(&server).await;
    let content = CachedContent::from_text("A long guide").with_model(model.as_str());
    let cache = client.cache().create_cache(content).await.unwrap();
    let request = GenerateContentRequest::new("Hi").with_cached_content(cache.cache_id().unwrap());
    client.generate_content(&model, &request).await.unwrap();
    let found = client.cache().list_caches_for_model(&model, Some(5), Some("a+b")).await.unwrap();
    assert_eq!(found.cached_contents[0].name, cache.name);
    create.assert_async().await;
    list.assert_async().await;
    generate.assert_async().await;
}

#[tokio::test]
async fn a_failed_create_is_not_repeated() {
    let mut server = Server::new_async().await;
    let create = server
        .mock("POST", format!("/v1/{PARENT}/cachedContents").as_str())
        .with_status(504)
        .expect(1)
        .create_async()
        .await;
    let config = Config {
        project_id: "test-project".into(),
        base_url_override: Some(server.url()),
        max_retries: 3,
        ..Config::default()
    };
    let client =
        VertexClient::with_config_and_auth_provider(config, Box::new(TestAuth)).await.unwrap();
    let cache = CachedContent::from_text("A long guide").with_model("gemini-3.8-flash");
    assert!(client.cache().create_cache(cache).await.is_err());
    create.assert_async().await;
}
