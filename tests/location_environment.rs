//! A Claude location from the environment. Alone in its file, because the
//! environment belongs to the whole process.

mod common;

use common::TestAuth;
use threatflux_vertex_rust_sdk::{config::Config, ModelDescriptor, VertexClient};

#[tokio::test]
async fn a_location_from_the_environment_is_checked_like_any_other() {
    std::env::set_var("VERTEX_ANTHROPIC_LOCATION", "evil.example/");
    let config = Config { project_id: "p".into(), ..Config::default() };
    let build = |config| VertexClient::with_config_and_auth_provider(config, Box::new(TestAuth));
    let error = build(config.clone()).await.err().expect("the location is not valid");
    assert!(error.to_string().contains("evil.example/"), "{error}");
    let auth = Box::new(TestAuth);
    assert!(VertexClient::with_auth_provider("p", "us-central1", auth).await.is_err());

    // A location in the configuration wins, so the variable does not matter.
    let mut explicit = config.clone();
    explicit.publisher_locations.insert("anthropic".into(), "eu".into());
    let client = build(explicit).await.unwrap();
    let model = ModelDescriptor::parse("claude-opus-5").unwrap();
    let endpoint = "https://aiplatform.eu.rep.googleapis.com";
    assert_eq!(client.context_for_model(&model).endpoint, endpoint);

    std::env::set_var("VERTEX_ANTHROPIC_LOCATION", "EU");
    let client = build(config).await.unwrap();
    assert_eq!(client.context_for_model(&model).endpoint, endpoint);
}
