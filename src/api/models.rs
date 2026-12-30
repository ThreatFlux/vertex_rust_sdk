//! Models API - List and get details about available models

use crate::client::{check_path_segment, with_page_query, VertexClient};
use crate::error::{ApiError, Result, VertexError};
use crate::model_descriptor::ModelDescriptor;
use crate::model_info::GEMINI_MODELS;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Model information
///
/// Vertex reports the name, version, launch stage, and actions of a publisher
/// model. It does not report display names, generation methods, or token limits,
/// so these are only set for models from
/// [`ModelsApi::get_gemini_models`].
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Model {
    /// Model name (e.g., "publishers/google/models/gemini-2.5-flash")
    pub name: String,

    /// Display name for the model
    #[serde(rename = "displayName")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,

    /// Description of the model
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,

    /// Version of the model
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,

    /// Supported generation methods (generateContent, streamGenerateContent, etc.)
    #[serde(rename = "supportedGenerationMethods")]
    #[serde(default)]
    pub supported_generation_methods: Vec<String>,

    /// Input token limit
    #[serde(rename = "inputTokenLimit")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_token_limit: Option<i64>,

    /// Output token limit
    #[serde(rename = "outputTokenLimit")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_token_limit: Option<i64>,

    /// Supported languages
    #[serde(rename = "supportedLanguages")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supported_languages: Option<Vec<String>>,

    /// Temperature range
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<TemperatureRange>,

    /// Top-P range
    #[serde(rename = "topP")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_p: Option<TopPRange>,

    /// Top-K range
    #[serde(rename = "topK")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_k: Option<i32>,

    /// Version ID of the publisher model
    #[serde(rename = "versionId")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_id: Option<String>,

    /// Launch stage, such as `GA` or `PUBLIC_PREVIEW`
    #[serde(rename = "launchStage")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launch_stage: Option<String>,

    /// State of the version, such as `VERSION_STATE_STABLE`
    #[serde(rename = "versionState")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_state: Option<String>,

    /// Whether the model is proprietary or open source
    #[serde(rename = "openSourceCategory")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_source_category: Option<String>,

    /// What you can do with the model in Model Garden, such as `deploy`
    #[serde(rename = "supportedActions")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supported_actions: Option<serde_json::Value>,
}

/// Temperature range for a model
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemperatureRange {
    pub min: f32,
    pub max: f32,
}

/// Top-P range for a model
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopPRange {
    pub min: f32,
    pub max: f32,
}

/// Response from list models API
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListModelsResponse {
    #[serde(rename = "publisherModels", alias = "models", default)]
    pub models: Vec<Model>,

    #[serde(rename = "nextPageToken", alias = "next_page_token")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_page_token: Option<String>,
}

/// Location information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Location {
    /// Location name (e.g., "projects/PROJECT_ID/locations/us-central1")
    pub name: String,

    /// Location ID (e.g., "us-central1")
    #[serde(rename = "locationId")]
    pub location_id: String,

    /// Display name for the location
    #[serde(rename = "displayName")]
    pub display_name: String,

    /// Labels for the location
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,

    /// Metadata for the location
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
}

/// Response from list locations API
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListLocationsResponse {
    pub locations: Vec<Location>,

    #[serde(rename = "nextPageToken")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_page_token: Option<String>,
}

/// Models API implementation
pub struct ModelsApi<'a> {
    client: &'a VertexClient,
}

impl<'a> ModelsApi<'a> {
    /// Create a new models API instance
    #[must_use]
    pub const fn new(client: &'a VertexClient) -> Self {
        Self { client }
    }

    /// List available models
    ///
    /// # Errors
    ///
    /// Returns an error if the publisher request fails or the response payload
    /// cannot be parsed.
    pub async fn list_models(
        &self,
        page_size: Option<i32>,
        page_token: Option<String>,
    ) -> Result<ListModelsResponse> {
        self.list_models_for_publisher("google", page_size, page_token).await
    }

    /// List models for a specific publisher
    ///
    /// # Errors
    ///
    /// Returns an error when the HTTP call fails or the response body cannot be
    /// parsed into `ListModelsResponse`.
    pub async fn list_models_for_publisher(
        &self,
        publisher: &str,
        page_size: Option<i32>,
        page_token: Option<String>,
    ) -> Result<ListModelsResponse> {
        check_path_segment(publisher, "publisher")?;
        let url = self.client.build_url(&format!("/v1beta1/publishers/{publisher}/models"));
        let url = with_page_query(&url, page_size, page_token.as_deref())?;

        let response = self.client.make_authenticated_get_request(&url).await?;

        if response.status().is_success() {
            let text = response.text().await.map_err(VertexError::Request)?;

            // Parse the response
            let result: ListModelsResponse =
                serde_json::from_str(&text).map_err(|e| VertexError::Api {
                    message: format!("Failed to parse models response: {e}"),
                    code: "PARSE_ERROR".to_string(),
                })?;
            Ok(result)
        } else {
            let error_text = response.text().await.unwrap_or_else(|_| "Unknown error".to_string());
            Err(VertexError::Api { message: error_text, code: "UNKNOWN".to_string() })
        }
    }

    /// Get details for a specific model
    ///
    /// # Errors
    ///
    /// Returns an error when the descriptor cannot be parsed or every HTTP
    /// attempt fails to return a valid model.
    pub async fn get_model(&self, model_name: &str) -> Result<Model> {
        let descriptor = ModelDescriptor::parse(model_name)?;
        let context = self.client.model_request_context(&descriptor);

        match self.fetch_model(&context.endpoint, &context.resource_path).await {
            Ok(model) => Ok(model),
            Err(primary_err) => {
                let provided_resource = model_name.trim_start().starts_with("projects/");
                if should_retry_with_publisher(&primary_err) && !provided_resource {
                    match self.fetch_model(&context.endpoint, &context.relative_path).await {
                        Ok(model) => Ok(model),
                        Err(fallback_err) => Err(fallback_err),
                    }
                } else {
                    Err(primary_err)
                }
            }
        }
    }

    /// List available locations/regions
    ///
    /// # Errors
    ///
    /// Returns an error when the HTTP request fails or the response cannot be
    /// deserialized.
    pub async fn list_locations(
        &self,
        page_size: Option<i32>,
        page_token: Option<String>,
    ) -> Result<ListLocationsResponse> {
        let project_id = self.client.project_id();
        let url = self.client.build_url(&format!("/v1/projects/{project_id}/locations"));
        let url = with_page_query(&url, page_size, page_token.as_deref())?;

        let response = self.client.make_authenticated_get_request(&url).await?;

        if response.status().is_success() {
            let result =
                response.json::<ListLocationsResponse>().await.map_err(VertexError::Request)?;
            Ok(result)
        } else {
            let error_text = response.text().await.unwrap_or_else(|_| "Unknown error".to_string());
            Err(VertexError::Api { message: error_text, code: "UNKNOWN".to_string() })
        }
    }

    /// List the Google models that support all of the given methods
    ///
    /// Reads every page of the list. Vertex does not report the methods of a
    /// model, so this uses [`Model::supports_method`].
    ///
    /// # Errors
    ///
    /// Returns an error if fetching a page of the model list fails, or if the
    /// service sends a page token twice, since the list would never end.
    pub async fn get_models_with_features(&self, features: &[&str]) -> Result<Vec<Model>> {
        let mut models = Vec::new();
        let mut page_token: Option<String> = None;
        let mut seen = HashSet::new();
        loop {
            let page = self.list_models(None, page_token.clone()).await?;
            models.extend(
                page.models
                    .into_iter()
                    .filter(|model| features.iter().all(|method| model.supports_method(method))),
            );
            let Some(next) = page.next_page_token.filter(|token| !token.is_empty()) else {
                return Ok(models);
            };
            if !seen.insert(next.clone()) {
                return Err(VertexError::api(
                    "PAGINATION",
                    "The model list repeats a page token, so it has no end",
                ));
            }
            page_token = Some(next);
        }
    }

    /// Return the built-in Gemini catalog and its supported SDK methods.
    ///
    /// Model access depends on the project and location. The catalog includes
    /// preview and restricted models.
    ///
    /// # Errors
    ///
    /// This function never returns an error.
    // Preserve the established async API even when the implementation is synchronous.
    #[allow(clippy::unused_async, clippy::unused_async_trait_impl)]
    pub async fn get_gemini_models(&self) -> Result<Vec<Model>> {
        Ok(GEMINI_MODELS
            .iter()
            .filter(|entry| !entry.methods.is_empty())
            .map(|entry| Model {
                name: entry.info.canonical_id.to_string(),
                display_name: Some(entry.info.display_name.to_string()),
                version: Some(entry.id.to_string()),
                supported_generation_methods: entry
                    .methods
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                input_token_limit: entry
                    .info
                    .context_window_tokens
                    .and_then(|limit| i64::try_from(limit).ok()),
                output_token_limit: entry.info.max_output_tokens.map(i64::from),
                ..Model::default()
            })
            .collect())
    }
}

impl ModelsApi<'_> {
    async fn fetch_model(&self, endpoint: &str, resource_path: &str) -> Result<Model> {
        let url =
            self.client.build_url_for_endpoint(endpoint, &format!("/v1beta1/{resource_path}"));
        let response = self.client.make_authenticated_get_request(&url).await?;

        if response.status().is_success() {
            let result = response.json::<Model>().await.map_err(VertexError::Request)?;
            Ok(result)
        } else {
            let status = response.status();
            let body = response.text().await.unwrap_or_else(|_| "Unknown error".to_string());

            serde_json::from_str::<ApiError>(&body).map_or_else(
                |_| {
                    if status.is_client_error() || status.is_server_error() {
                        Err(VertexError::Http { status: status.as_u16(), message: body })
                    } else {
                        Err(VertexError::Api { code: "UNKNOWN".to_string(), message: body })
                    }
                },
                |api_error| Err(VertexError::from(api_error)),
            )
        }
    }
}

fn should_retry_with_publisher(error: &VertexError) -> bool {
    match error {
        VertexError::Api { code, .. } => code.eq_ignore_ascii_case("NOT_FOUND"),
        VertexError::Http { status, .. } => *status == 404 || *status == 501,
        _ => false,
    }
}

impl Model {
    /// Get the short name of the model (without the full path)
    #[must_use]
    pub fn short_name(&self) -> &str {
        if let Some(last_part) = self.name.split('/').next_back() {
            last_part
        } else {
            &self.name
        }
    }

    /// Check if the model supports a specific generation method
    ///
    /// Uses the methods that the service reported, or else the SDK's built-in
    /// catalog. Returns false for a model that is in neither.
    #[must_use]
    pub fn supports_method(&self, method: &str) -> bool {
        if !self.supported_generation_methods.is_empty() {
            return self.supported_generation_methods.iter().any(|value| value == method);
        }
        let id = self.short_name().split('@').next().unwrap_or_default();
        GEMINI_MODELS.iter().any(|entry| entry.id == id && entry.methods.contains(&method))
    }

    /// Check if this is a Gemini model
    #[must_use]
    pub fn is_gemini(&self) -> bool {
        self.name.contains("gemini")
    }

    /// Get the model family (e.g., "gemini-2.5-flash", "gemini-2.5-pro")
    #[must_use]
    pub fn family(&self) -> Option<String> {
        if let Some(short_name) = self.name.split('/').next_back() {
            // Remove version suffix if present (e.g., "-001")
            if let Some(last_dash) = short_name.rfind('-') {
                let potential_version = &short_name[last_dash + 1..];
                if potential_version.chars().all(|c| c.is_ascii_digit()) {
                    return Some(short_name[..last_dash].to_string());
                }
            }
            Some(short_name.to_string())
        } else {
            None
        }
    }
}

impl Location {
    /// Check if this location supports Vertex AI
    #[must_use]
    pub const fn supports_vertex_ai(&self) -> bool {
        // Most locations support Vertex AI, but we can add specific checks here
        true
    }

    /// Get the region code (e.g., "us-central1")
    #[must_use]
    pub fn region(&self) -> &str {
        &self.location_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{auth::AuthProvider, client::VertexClient, config::Config};
    use async_trait::async_trait;
    use mockito::{Matcher, Mock, Server, ServerGuard};

    #[test]
    fn list_models_response_accepts_models_alias() {
        let payload = r#"{
            "models": [{
                "name": "publishers/anthropic/models/claude-haiku-4-5@20251001",
                "displayName": "Claude 4.5 Haiku",
                "supportedGenerationMethods": ["generateContent"]
            }],
            "next_page_token": "abc123"
        }"#;

        let response: ListModelsResponse =
            serde_json::from_str(payload).expect("models response parsed");
        assert_eq!(response.models.len(), 1);
        assert_eq!(
            response.models[0].name,
            "publishers/anthropic/models/claude-haiku-4-5@20251001"
        );
        assert_eq!(response.next_page_token.as_deref(), Some("abc123"));
    }

    #[test]
    fn test_model_short_name() {
        let model = Model {
            name: "publishers/google/models/gemini-2.5-flash".to_string(),
            display_name: Some("Gemini 2.5 Flash".to_string()),
            description: Some("Test model".to_string()),
            supported_generation_methods: vec!["generateContent".to_string()],
            ..Default::default()
        };

        assert_eq!(model.short_name(), "gemini-2.5-flash");
    }

    #[test]
    fn test_model_family() {
        let model = Model {
            name: "publishers/google/models/gemini-2.5-flash".to_string(),
            display_name: Some("Gemini 2.0 Flash".to_string()),
            description: Some("Test model".to_string()),
            supported_generation_methods: vec!["generateContent".to_string()],
            ..Default::default()
        };

        assert_eq!(model.family(), Some("gemini-2.5-flash".to_string()));
    }

    #[test]
    fn test_model_supports_method() {
        let model = Model {
            name: "test-model".to_string(),
            display_name: Some("Test Model".to_string()),
            description: Some("Test model".to_string()),
            supported_generation_methods: vec![
                "generateContent".to_string(),
                "streamGenerateContent".to_string(),
            ],
            ..Default::default()
        };

        assert!(model.supports_method("generateContent"));
        assert!(model.supports_method("streamGenerateContent"));
        assert!(!model.supports_method("countTokens"));
    }

    struct TestAuthProvider;

    #[async_trait]
    impl AuthProvider for TestAuthProvider {
        async fn get_token(&self) -> anyhow::Result<String> {
            Ok("test-token".to_string())
        }

        async fn refresh_if_needed(&self) -> anyhow::Result<()> {
            Ok(())
        }
    }

    async fn client_for_server(server: &Server) -> VertexClient {
        let mut config = Config {
            project_id: "test-project".to_string(),
            region: "us-central1".to_string(),
            ..Config::default()
        };
        config.base_url_override = Some(server.url().trim_end_matches('/').to_string());

        VertexClient::with_config_and_auth_provider(config, Box::new(TestAuthProvider))
            .await
            .expect("vertex client")
    }

    #[tokio::test]
    #[allow(clippy::significant_drop_tightening)]
    async fn builtin_gemini_catalog_lists_model_specific_methods() {
        let server = Server::new_async().await;
        let client = client_for_server(&server).await;
        let models = client.models().get_gemini_models().await.unwrap();
        let find_model = |id| models.iter().find(|model| model.short_name() == id).unwrap();

        let argon = find_model("gemini-4-argon");
        assert_eq!(argon.input_token_limit, Some(1_048_576));
        assert!(argon.supports_method("generateContent"));
        assert!(argon.supports_method("interactions"));

        let omni = find_model("gemini-omni-1.2-flash");
        assert!(omni.supports_method("interactions"));
        assert!(!omni.supports_method("generateContent"));
        assert!(find_model("gemini-3.8-live").supports_method("BidiGenerateContent"));
        assert!(find_model("gemini-embedding-2").supports_method("embedContent"));
    }

    #[tokio::test]
    #[allow(clippy::significant_drop_tightening)]
    async fn features_come_from_the_catalog_for_every_page() {
        let mut server = Server::new_async().await;
        let path = "/v1beta1/publishers/google/models";
        let first = server
            .mock("GET", path)
            .match_query(Matcher::Missing)
            .with_body(
                r#"{"publisherModels": [
                    {"name": "publishers/google/models/gemini-3.8-flash", "versionId": "default",
                        "openSourceCategory": "PROPRIETARY", "launchStage": "GA",
                        "supportedActions": {"openGenerationAiStudio": {}}},
                    {"name": "publishers/google/models/imagetext"}
                ], "nextPageToken": "a+b="}"#,
            )
            .create_async()
            .await;
        let second = server
            .mock("GET", path)
            .match_query(Matcher::Exact("pageToken=a%2Bb%3D".into()))
            .with_body(
                r#"{"publisherModels": [
                    {"name": "publishers/google/models/gemini-embedding-2"},
                    {"name": "publishers/google/models/gemini-4-neon"}
                ]}"#,
            )
            .create_async()
            .await;
        let client = client_for_server(&server).await;
        let models = client.models().get_models_with_features(&["generateContent"]).await.unwrap();
        let names: Vec<_> = models.iter().map(Model::short_name).collect();
        assert_eq!(names, ["gemini-3.8-flash", "gemini-4-neon"]);
        assert_eq!(models[0].launch_stage.as_deref(), Some("GA"));
        assert_eq!(models[0].version_id.as_deref(), Some("default"));
        assert!(models[0].supported_actions.is_some());
        first.assert_async().await;
        second.assert_async().await;
    }

    /// Mock the pages of the model list: the token that asks for each, and its reply.
    async fn list_pages(server: &mut ServerGuard, pages: &[(&str, &str)]) -> Vec<Mock> {
        let mut mocks = Vec::new();
        for (token, reply) in pages {
            let query = if token.is_empty() {
                Matcher::Missing
            } else {
                Matcher::Exact(format!("pageToken={token}"))
            };
            let mock = server
                .mock("GET", "/v1beta1/publishers/google/models")
                .match_query(query)
                .with_body(reply)
                .expect(1)
                .create_async()
                .await;
            mocks.push(mock);
        }
        mocks
    }

    #[tokio::test]
    #[allow(clippy::significant_drop_tightening)]
    async fn a_repeated_page_token_is_an_error() {
        let to_a = r#"{"publisherModels": [{"name": "gemini-3.8-flash"}], "nextPageToken": "A"}"#;
        let to_b = r#"{"publisherModels": [{"name": "gemini-4-neon"}], "nextPageToken": "B"}"#;
        // The tokens arrive as A, A and as A, B, A.
        for pages in [vec![("", to_a), ("A", to_a)], vec![("", to_a), ("A", to_b), ("B", to_a)]] {
            let mut server = Server::new_async().await;
            let mocks = list_pages(&mut server, &pages).await;
            let client = client_for_server(&server).await;
            let error = client.models().get_models_with_features(&[]).await.unwrap_err();
            assert!(error.to_string().contains("repeats a page token"), "{error}");
            for mock in mocks {
                mock.assert_async().await;
            }
        }
    }

    #[tokio::test]
    #[allow(clippy::significant_drop_tightening)]
    async fn an_empty_page_does_not_end_the_list() {
        let mut server = Server::new_async().await;
        let last = r#"{"publisherModels": [{"name": "gemini-3.8-flash"}], "nextPageToken": ""}"#;
        let pages = [
            ("", r#"{"publisherModels": [], "nextPageToken": "A"}"#),
            ("A", r#"{"nextPageToken": "B"}"#),
            ("B", last),
        ];
        let mocks = list_pages(&mut server, &pages).await;
        let client = client_for_server(&server).await;
        let models = client.models().get_models_with_features(&[]).await.unwrap();
        assert_eq!(models.len(), 1);
        for mock in mocks {
            mock.assert_async().await;
        }
    }

    #[tokio::test]
    #[allow(clippy::significant_drop_tightening)]
    async fn get_model_prefers_project_scoped_resource() {
        let model = {
            let mut server = Server::new_async().await;
            let project_path = "/v1beta1/projects/test-project/locations/us-central1/publishers/google/models/gemini-2.5-flash";

            let _project_mock = server
                .mock("GET", project_path)
                .with_status(200)
                .with_header("content-type", "application/json")
                .with_body(
                    r#"{"name":"publishers/google/models/gemini-2.5-flash","displayName":"Gemini 2.5 Flash"}"#,
                )
                .create_async()
                .await;

            let client = client_for_server(&server).await;

            client
                .models()
                .get_model("publishers/google/models/gemini-2.5-flash")
                .await
                .expect("model fetched")
        };

        assert_eq!(model.name, "publishers/google/models/gemini-2.5-flash");
        assert_eq!(model.display_name.as_deref(), Some("Gemini 2.5 Flash"));
    }

    #[tokio::test]
    #[allow(clippy::significant_drop_tightening)]
    async fn get_model_falls_back_to_publisher_scope_on_not_found() {
        let model = {
            let mut server = Server::new_async().await;

            let _primary_mock = server
                .mock(
                    "GET",
                    Matcher::Regex(
                        r"/v1beta1/.*projects/test-project/locations/.*/publishers/anthropic/models/claude-sonnet-4-5.*"
                            .to_string(),
                    ),
                )
                .with_status(404)
                .with_header("content-type", "application/json")
                .with_body(
                    r#"{"error":{"code":404,"message":"not found","status":"NOT_FOUND"}}"#,
                )
                .create_async()
                .await;

            let _fallback_mock = server
                .mock(
                    "GET",
                    Matcher::Regex(
                        r"/v1beta1/.*publishers/anthropic/models/claude-sonnet-4-5.*".to_string(),
                    ),
                )
                .with_status(200)
                .with_header("content-type", "application/json")
                .with_body(
                    r#"{"name":"publishers/anthropic/models/claude-sonnet-4-5","displayName":"Claude 4.5 Sonnet"}"#,
                )
                .create_async()
                .await;

            let client = client_for_server(&server).await;

            client
                .models()
                .get_model("publishers/anthropic/models/claude-sonnet-4-5")
                .await
                .expect("model fetched")
        };

        assert_eq!(model.name, "publishers/anthropic/models/claude-sonnet-4-5");
        assert_eq!(model.display_name.as_deref(), Some("Claude 4.5 Sonnet"));
    }
}
