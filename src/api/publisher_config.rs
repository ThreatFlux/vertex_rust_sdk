//! Configuration of a publisher model for a project.
//!
//! A project can log the traffic of a publisher model, share its data with the
//! model's provider, and opt in to provider features. Some partner models
//! refuse every request until data sharing is on. Nothing in this module turns
//! a setting on by itself: the caller decides, and only the fields that the
//! caller sets are sent.

use reqwest::Response;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::client::{check_path_segment, VertexClient};
use crate::error::{ApiError, Result, VertexError};
use crate::model_descriptor::ModelDescriptor;

/// Configuration of a publisher model.
///
/// The default is empty and enables nothing. Setting an empty configuration
/// without an update mask clears the one that the model has.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublisherModelConfig {
    /// Provider that the project shares this model's data with.
    ///
    /// **Enabling this sends your data to the model's provider.** A model that
    /// requires data sharing rejects predictions unless this names the model's
    /// own publisher. Check what the provider may do with the data first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_sharing_enabled_provider: Option<DataSharingProvider>,
    /// Logging of requests and responses, with their content, to `BigQuery`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logging_config: Option<RequestResponseLoggingConfig>,
    /// Logging of metadata about each request, such as the principal and token
    /// usage, to Cloud Logging.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inference_event_logging_config: Option<InferenceEventLoggingConfig>,
    /// Settings that only Claude models have.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claude_feature_config: Option<ClaudeFeatureConfig>,
}

impl PublisherModelConfig {
    /// Share this model's data with a provider.
    ///
    /// **This sends your data to that provider** once the configuration is set.
    /// Use [`DataSharingProvider::Unspecified`] to name no provider.
    #[must_use]
    pub fn with_data_sharing(mut self, provider: DataSharingProvider) -> Self {
        self.data_sharing_enabled_provider = Some(provider);
        self
    }

    /// Set the logging of requests and responses to `BigQuery`.
    #[must_use]
    pub fn with_logging(mut self, logging: RequestResponseLoggingConfig) -> Self {
        self.logging_config = Some(logging);
        self
    }

    /// Turn the Cloud Logging log of request metadata on or off.
    #[must_use]
    pub fn with_inference_event_logging(mut self, enabled: bool) -> Self {
        let state = if enabled { LoggingState::Enabled } else { LoggingState::Disabled };
        self.inference_event_logging_config =
            Some(InferenceEventLoggingConfig { state: Some(state) });
        self
    }

    /// Set the settings that only Claude models have.
    #[must_use]
    pub const fn with_claude_features(mut self, features: ClaudeFeatureConfig) -> Self {
        self.claude_feature_config = Some(features);
        self
    }
}

/// Model provider that a project can share data with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum DataSharingProvider {
    /// No provider.
    #[default]
    #[serde(rename = "MODEL_PROVIDER_UNSPECIFIED")]
    Unspecified,
    /// Anthropic.
    #[serde(rename = "ANTHROPIC")]
    Anthropic,
    /// A provider that this version does not know.
    #[serde(untagged)]
    Other(String),
}

/// Logging of requests and responses to a `BigQuery` table.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestResponseLoggingConfig {
    /// Whether logging is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Fraction of requests to log, above 0 and up to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sampling_rate: Option<f64>,
    /// Fraction of failed requests to log, from 0 to 1. Vertex only logs
    /// errors that are not transient.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_sampling_rate: Option<f64>,
    /// Where to write the log.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bigquery_destination: Option<BigQueryDestination>,
    /// Whether to also write the logs of large models in the OpenTelemetry
    /// format, to the `otel_log` column. Off when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_otel_logging: Option<bool>,
    /// Schema version of the table, such as `v1`. Vertex sets it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_response_logging_schema_version: Option<String>,
}

impl RequestResponseLoggingConfig {
    /// Log a fraction of the requests to `BigQuery`.
    ///
    /// See [`BigQueryDestination::output_uri`] for the forms of the URI.
    #[must_use]
    pub fn to_bigquery<S: Into<String>>(output_uri: S, sampling_rate: f64) -> Self {
        Self {
            enabled: Some(true),
            sampling_rate: Some(sampling_rate),
            bigquery_destination: Some(BigQueryDestination { output_uri: output_uri.into() }),
            ..Self::default()
        }
    }
}

/// `BigQuery` location to write to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BigQueryDestination {
    /// `bq://project`, `bq://project.dataset` or `bq://project.dataset.table`.
    ///
    /// Vertex creates the dataset and table when only the project is given.
    /// With a full table reference, the dataset must exist and the table must
    /// not.
    pub output_uri: String,
}

/// Logging of the `aiplatform.googleapis.com/inference_request` log.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InferenceEventLoggingConfig {
    /// Whether the log is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<LoggingState>,
}

/// Whether inference event logging is on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum LoggingState {
    /// Not specified. Vertex treats it as disabled.
    #[default]
    #[serde(rename = "STATE_UNSPECIFIED")]
    Unspecified,
    /// Logging is on.
    #[serde(rename = "ENABLED")]
    Enabled,
    /// Logging is off.
    #[serde(rename = "DISABLED")]
    Disabled,
    /// A state that this version does not know.
    #[serde(untagged)]
    Other(String),
}

/// Settings that only Claude models have.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeFeatureConfig {
    /// Whether the project uses advanced AI features with this model.
    ///
    /// **Enabling this opts in to data retention.**
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advanced_ai_enabled: Option<bool>,
    /// Whether the project joined the Cyber Verification Program for this
    /// model, which also opts in to data retention.
    ///
    /// Google deprecated this field and no longer consults it. Use
    /// [`Self::advanced_ai_enabled`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cyber_verification_program_enabled: Option<bool>,
}

/// Long-running operation that applies a publisher model configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PublisherModelConfigOperation {
    /// Name that the service gave the operation.
    pub name: String,
    /// Whether the operation ended, with either `error` or `response`.
    pub done: bool,
    /// Why the operation failed or was cancelled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<OperationError>,
    /// Result of an operation that succeeded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response: Option<Value>,
    /// Progress and other information about the operation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
}

/// Why a long-running operation failed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OperationError {
    /// `google.rpc.Code` value.
    pub code: i32,
    /// Message for developers, in English.
    pub message: String,
    /// Structured details.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<Value>,
}

impl VertexClient {
    /// Read the project's configuration of a publisher model.
    ///
    /// The configuration is read in the location that this client sends the
    /// model's requests to, see [`Self::set_publisher_model_config`]. This is a
    /// `v1beta1` method, whatever API version the client is configured with.
    ///
    /// # Errors
    ///
    /// Returns an error when the model name is invalid, the request fails, or
    /// the response cannot be parsed.
    pub async fn publisher_model_config(&self, model: &str) -> Result<PublisherModelConfig> {
        let url = self.publisher_config_url(model, "fetchPublisherModelConfig")?;
        decode(self.make_authenticated_get_request(&url).await?).await
    }

    /// Change the project's configuration of a publisher model.
    ///
    /// **This changes a setting for everyone who uses the project**, and
    /// [`PublisherModelConfig::data_sharing_enabled_provider`] sends your data
    /// to the model's provider. The SDK never enables that on its own.
    ///
    /// `update_mask` lists the fields to overwrite, separated by commas, such
    /// as `dataSharingEnabledProvider`. The other fields keep their values.
    /// Without a mask, the configuration replaces the existing one, and every
    /// field that is not set is cleared.
    ///
    /// The configuration is addressed by project, location, and model. This
    /// client uses the location that it sends the model's requests to, which
    /// can differ from [`Self::location`]. A project or location inside a full
    /// model name is ignored, as in other calls. Google does not document that a
    /// configuration applies in other locations, so set it with a client for
    /// each location that you use.
    ///
    /// The request is sent once, without retries. Vertex applies the change in
    /// a long-running operation, whose [`error`](PublisherModelConfigOperation::error)
    /// can report a failure. Google documents no path to poll the operation of
    /// a publisher model, so read the configuration back with
    /// [`Self::publisher_model_config`] to see whether the change is in place.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use threatflux_vertex_rust_sdk::{DataSharingProvider, PublisherModelConfig, VertexClient};
    ///
    /// # async fn example(client: VertexClient) -> Result<(), Box<dyn std::error::Error>> {
    /// // Agree to send this model's data to Anthropic, and change nothing else.
    /// let config = PublisherModelConfig::default().with_data_sharing(DataSharingProvider::Anthropic);
    /// let operation = client
    ///     .set_publisher_model_config("claude-sonnet-5", &config, Some("dataSharingEnabledProvider"))
    ///     .await?;
    /// println!("{} done: {}", operation.name, operation.done);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns an error when the model name is invalid, the update mask is
    /// blank, the request fails, or the response cannot be parsed.
    pub async fn set_publisher_model_config(
        &self,
        model: &str,
        config: &PublisherModelConfig,
        update_mask: Option<&str>,
    ) -> Result<PublisherModelConfigOperation> {
        // Vertex reads a blank mask as "replace everything".
        if update_mask.is_some_and(|mask| mask.trim().is_empty()) {
            return Err(VertexError::configuration(
                "The update mask is blank. Pass None to replace the whole configuration",
            ));
        }
        let url = self.publisher_config_url(model, "setPublisherModelConfig")?;
        let request =
            SetPublisherModelConfigRequest { publisher_model_config: config, update_mask };
        let post = self.http_client().post(url).json(&request);
        decode(self.authorize(post).await?.send().await?).await
    }

    fn publisher_config_url(&self, model: &str, method: &str) -> Result<String> {
        let descriptor = ModelDescriptor::parse(model)?;
        check_path_segment(descriptor.publisher(), "publisher")?;
        check_path_segment(descriptor.model(), "model")?;
        let context = self.model_request_context(&descriptor);
        let path = format!("/v1beta1/{}:{method}", context.resource_path);
        Ok(self.build_url_for_endpoint(&context.endpoint, &path))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SetPublisherModelConfigRequest<'a> {
    publisher_model_config: &'a PublisherModelConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    update_mask: Option<&'a str>,
}

async fn decode<T: DeserializeOwned>(response: Response) -> Result<T> {
    let status = response.status();
    if status.is_success() {
        return response.json().await.map_err(VertexError::Request);
    }
    let body = response.text().await?;
    Err(serde_json::from_str::<ApiError>(&body)
        .map_or_else(|_| VertexError::http(status.as_u16(), body), VertexError::from))
}
