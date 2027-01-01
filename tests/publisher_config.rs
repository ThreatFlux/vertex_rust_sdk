//! Publisher model configuration, as the `v1beta1` API description shows it.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

mod common;

use common::{client, get, post, TestAuth};
use mockito::{Matcher, Server};
use serde_json::json;
use threatflux_vertex_rust_sdk::{
    config::Config, ClaudeFeatureConfig, DataSharingProvider, LoggingState, PublisherModelConfig,
    RequestResponseLoggingConfig, VertexClient, VertexError,
};

const MODEL: &str =
    "/v1beta1/projects/test-project/locations/global/publishers/anthropic/models/claude-sonnet-5";

#[tokio::test]
async fn reads_every_field_of_a_configuration() {
    let mut server = Server::new_async().await;
    let reply = json!({
        "dataSharingEnabledProvider": "ANTHROPIC",
        "loggingConfig": {
            "enabled": true, "samplingRate": 0.5, "errorSamplingRate": 1.0,
            "bigqueryDestination": {"outputUri": "bq://test-project.logs.requests"},
            "enableOtelLogging": true, "requestResponseLoggingSchemaVersion": "v2"
        },
        "inferenceEventLoggingConfig": {"state": "ENABLED"},
        "claudeFeatureConfig": {
            "advancedAiEnabled": true, "cyberVerificationProgramEnabled": false
        }
    });
    let fetch = get(&mut server, &format!("{MODEL}:fetchPublisherModelConfig"), &reply).await;

    let config = client(&server).await.publisher_model_config("claude-sonnet-5").await.unwrap();

    assert_eq!(config.data_sharing_enabled_provider, Some(DataSharingProvider::Anthropic));
    let logging = config.logging_config.as_ref().unwrap();
    assert_eq!(logging.sampling_rate, Some(0.5));
    assert_eq!(logging.request_response_logging_schema_version.as_deref(), Some("v2"));
    assert_eq!(serde_json::to_value(&config).unwrap(), reply);
    fetch.assert_async().await;
}

#[tokio::test]
async fn keeps_unknown_values_and_reads_an_empty_configuration() {
    let mut server = Server::new_async().await;
    let reply = json!({
        "dataSharingEnabledProvider": "NEW_PROVIDER",
        "inferenceEventLoggingConfig": {"state": "PAUSED"},
        "newSetting": {"enabled": true}
    });
    get(&mut server, &format!("{MODEL}:fetchPublisherModelConfig"), &reply).await;
    let gemini =
        MODEL.replace("anthropic/models/claude-sonnet-5", "google/models/gemini-3.8-flash");
    get(&mut server, &format!("{gemini}:fetchPublisherModelConfig"), &json!({})).await;
    let client = client(&server).await;

    let config = client.publisher_model_config("claude-sonnet-5").await.unwrap();
    assert_eq!(
        config.data_sharing_enabled_provider,
        Some(DataSharingProvider::Other("NEW_PROVIDER".into()))
    );
    assert_eq!(
        config.inference_event_logging_config.unwrap().state,
        Some(LoggingState::Other("PAUSED".into()))
    );

    let config = client.publisher_model_config("gemini-3.8-flash").await.unwrap();
    assert_eq!(config, PublisherModelConfig::default());
}

#[tokio::test]
async fn enables_data_sharing_without_touching_other_fields() {
    let mut server = Server::new_async().await;
    let name = "projects/123/locations/global/operations/456";
    let set = post(
        &mut server,
        &format!("{MODEL}:setPublisherModelConfig"),
        json!({
            "publisherModelConfig": {"dataSharingEnabledProvider": "ANTHROPIC"},
            "updateMask": "dataSharingEnabledProvider"
        }),
        &json!({"name": name, "metadata": {"genericMetadata": {}}}),
    )
    .await;
    let config = PublisherModelConfig::default().with_data_sharing(DataSharingProvider::Anthropic);

    let operation = client(&server)
        .await
        .set_publisher_model_config("claude-sonnet-5", &config, Some("dataSharingEnabledProvider"))
        .await
        .unwrap();

    assert_eq!(operation.name, name);
    assert!(!operation.done);
    assert!(operation.error.is_none() && operation.response.is_none());
    assert!(operation.metadata.is_some());
    set.assert_async().await;
}

#[tokio::test]
async fn replaces_the_whole_configuration_and_reports_a_failed_operation() {
    let mut server = Server::new_async().await;
    let set = post(
        &mut server,
        &format!("{MODEL}:setPublisherModelConfig"),
        json!({"publisherModelConfig": {
            "loggingConfig": {
                "enabled": true, "samplingRate": 0.1,
                "bigqueryDestination": {"outputUri": "bq://test-project"}
            },
            "inferenceEventLoggingConfig": {"state": "DISABLED"},
            "claudeFeatureConfig": {"advancedAiEnabled": false}
        }}),
        &json!({
            "name": "projects/123/locations/global/operations/456",
            "done": true,
            "error": {"code": 7, "message": "No access to the dataset", "details": []}
        }),
    )
    .await;
    let config = PublisherModelConfig::default()
        .with_logging(RequestResponseLoggingConfig::to_bigquery("bq://test-project", 0.1))
        .with_inference_event_logging(false)
        .with_claude_features(ClaudeFeatureConfig {
            advanced_ai_enabled: Some(false),
            ..ClaudeFeatureConfig::default()
        });

    let operation = client(&server)
        .await
        .set_publisher_model_config("claude-sonnet-5", &config, None)
        .await
        .unwrap();

    assert!(operation.done);
    let error = operation.error.unwrap();
    assert_eq!((error.code, error.message.as_str()), (7, "No access to the dataset"));
    set.assert_async().await;
}

#[tokio::test]
async fn sends_a_change_once_and_returns_the_api_error() {
    let mut server = Server::new_async().await;
    let set = server
        .mock("POST", format!("{MODEL}:setPublisherModelConfig").as_str())
        .with_status(503)
        .with_body(
            json!({"error": {
                "code": 503, "message": "Try again later", "status": "UNAVAILABLE"
            }})
            .to_string(),
        )
        .expect(1)
        .create_async()
        .await;
    let config = Config {
        project_id: "test-project".to_string(),
        base_url_override: Some(server.url()),
        max_retries: 2,
        ..Config::default()
    };
    let client =
        VertexClient::with_config_and_auth_provider(config, Box::new(TestAuth)).await.unwrap();

    let error = client
        .set_publisher_model_config("claude-sonnet-5", &PublisherModelConfig::default(), None)
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        VertexError::Api { code, message } if code == "UNAVAILABLE" && message == "Try again later"
    ));
    set.assert_async().await;
}

#[tokio::test]
async fn rejects_a_blank_mask_and_unsafe_model_names_before_sending() {
    let mut server = Server::new_async().await;
    let any = server.mock("POST", Matcher::Any).expect(0).create_async().await;
    let client = client(&server).await;
    let config = PublisherModelConfig::default();

    for (model, mask) in [
        ("claude-sonnet-5", Some(" ")),
        ("claude-sonnet-5?x=1", None),
        ("publishers/anthropic/models/../claude-sonnet-5", None),
    ] {
        let error = client.set_publisher_model_config(model, &config, mask).await.unwrap_err();
        assert!(matches!(error, VertexError::Configuration { .. }), "{model}");
    }
    any.assert_async().await;
}

#[test]
fn the_default_configuration_enables_nothing() {
    assert_eq!(serde_json::to_value(PublisherModelConfig::default()).unwrap(), json!({}));
}
