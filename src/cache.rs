//! Context caching functionality for Vertex AI
//!
//! Context caching allows caching large contexts (like documents, system instructions)
//! for reuse across multiple requests, reducing latency and costs.

use crate::client::{with_page_query, VertexClient};
use crate::error::{Result, VertexError};
use crate::model_descriptor::ModelDescriptor;
use crate::types::Content;
use crate::Timestamp;
use reqwest::Response;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fs;

/// Cached content for reuse across requests
///
/// Creating a cache needs a model, because a cache only works with the model
/// it was created for. Vertex treats `contents`, `system_instruction`,
/// `tools`, `tool_config`, `ttl`, and `encryption_spec` as input only, so they
/// are empty in the resources that the service returns.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CachedContent {
    /// Unique cache identifier
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Model the cache is for, as a short ID or a resource name. A tuned model
    /// goes by the name of its endpoint.
    ///
    /// [`CacheApi::create_cache`] expands a short ID to the full resource name
    /// that the API expects.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Display name for the cache
    #[serde(rename = "displayName")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Content to be cached
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contents: Vec<Content>,
    /// System instruction to be cached
    #[serde(rename = "systemInstruction")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_instruction: Option<Content>,
    /// Tools available for cached content
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<crate::types::Tool>>,
    /// Tool configuration shared by the cached tools
    #[serde(rename = "toolConfig")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_config: Option<crate::types::ToolConfig>,
    /// Customer-managed encryption key for the cache
    #[serde(rename = "encryptionSpec")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encryption_spec: Option<EncryptionSpec>,
    /// Time to live (TTL) in seconds
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl: Option<String>,
    /// Cache expiration time
    #[serde(rename = "expireTime")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expire_time: Option<Timestamp>,
    /// Cache creation time
    #[serde(rename = "createTime")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub create_time: Option<Timestamp>,
    /// Cache last update time
    #[serde(rename = "updateTime")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_time: Option<Timestamp>,
    /// Usage metadata
    #[serde(rename = "usageMetadata")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_metadata: Option<CacheUsageMetadata>,
}

#[allow(clippy::missing_const_for_fn)]
impl CachedContent {
    /// Create a new cache with contents
    #[must_use]
    pub fn new(contents: Vec<Content>) -> Self {
        Self {
            contents,
            ttl: Some("3600s".to_string()), // Default 1 hour TTL
            ..Self::default()
        }
    }

    /// Create a cache from a single text content
    #[must_use]
    pub fn from_text<S: Into<String>>(text: S) -> Self {
        let content = Content::user_text(text);
        Self::new(vec![content])
    }

    /// Create a cache from file content
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be read.
    pub fn from_file<P: AsRef<std::path::Path>>(file_path: P) -> Result<Self> {
        let content = fs::read_to_string(file_path).map_err(VertexError::Io)?;
        Ok(Self::from_text(content))
    }

    /// Set the model that the cache is for
    ///
    /// Use the same model, project, and location for the requests that read
    /// the cache.
    #[must_use]
    pub fn with_model<S: Into<String>>(mut self, model: S) -> Self {
        self.model = Some(model.into());
        self
    }

    /// Set display name
    #[must_use]
    pub fn with_display_name<S: Into<String>>(mut self, display_name: S) -> Self {
        self.display_name = Some(display_name.into());
        self
    }

    /// Set system instruction
    #[must_use]
    pub fn with_system_instruction(mut self, instruction: Content) -> Self {
        self.system_instruction = Some(instruction);
        self
    }

    /// Set system instruction from text
    #[must_use]
    pub fn with_system_text<S: Into<String>>(mut self, text: S) -> Self {
        self.system_instruction = Some(Content::system_text(text));
        self
    }

    /// Set tools
    #[must_use]
    pub fn with_tools(mut self, tools: Vec<crate::types::Tool>) -> Self {
        self.tools = Some(tools);
        self
    }

    /// Set the tool configuration shared by the cached tools
    #[must_use]
    pub fn with_tool_config(mut self, tool_config: crate::types::ToolConfig) -> Self {
        self.tool_config = Some(tool_config);
        self
    }

    /// Encrypt the cache with a Cloud KMS key in the same region
    #[must_use]
    pub fn with_kms_key<S: Into<String>>(mut self, kms_key_name: S) -> Self {
        self.encryption_spec = Some(EncryptionSpec::new(kms_key_name));
        self
    }

    /// Set TTL (time to live) in seconds
    #[must_use]
    pub fn with_ttl_seconds(mut self, ttl_seconds: u64) -> Self {
        self.ttl = Some(format!("{ttl_seconds}s"));
        self
    }

    /// Set TTL (time to live) in minutes
    #[must_use]
    pub fn with_ttl_minutes(self, ttl_minutes: u64) -> Self {
        self.with_ttl_seconds(ttl_minutes * 60)
    }

    /// Set TTL (time to live) in hours
    #[must_use]
    pub fn with_ttl_hours(self, ttl_hours: u64) -> Self {
        self.with_ttl_seconds(ttl_hours * 3600)
    }

    /// Get the cache ID (extracted from name)
    #[must_use]
    pub fn cache_id(&self) -> Option<String> {
        self.name.as_ref().and_then(|name| {
            // Extract cache ID from full resource name
            // Format: projects/{project}/locations/{location}/cachedContents/{cache_id}
            name.split('/').next_back().map(str::to_string)
        })
    }

    /// Check if cache has expired
    #[must_use]
    pub fn is_expired(&self) -> bool {
        self.expire_time.is_some_and(|expire_time| Timestamp::now() > expire_time)
    }

    /// Get remaining TTL in seconds
    #[must_use]
    pub fn remaining_ttl_seconds(&self) -> Option<i64> {
        self.expire_time
            .map(|expire_time| expire_time.duration_since(Timestamp::now()).as_secs().max(0))
    }
}

/// Customer-managed encryption key for a Vertex AI resource
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptionSpec {
    /// Cloud KMS key resource name, in the same region as the resource
    #[serde(rename = "kmsKeyName")]
    pub kms_key_name: String,
}

impl EncryptionSpec {
    /// Use the given Cloud KMS key resource name
    #[must_use]
    pub fn new<S: Into<String>>(kms_key_name: S) -> Self {
        Self { kms_key_name: kms_key_name.into() }
    }
}

/// Request to create a cached content
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateCachedContentRequest {
    /// Cached content to create
    #[serde(flatten)]
    pub cached_content: CachedContent,
}

impl CreateCachedContentRequest {
    /// Create a new request
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn new(cached_content: CachedContent) -> Self {
        Self { cached_content }
    }
}

/// Request to update cached content TTL
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCachedContentRequest {
    /// Updated TTL
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl: Option<String>,
    /// Updated expiration time
    #[serde(rename = "expireTime")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expire_time: Option<Timestamp>,
}

impl UpdateCachedContentRequest {
    /// Create a new request with TTL in seconds
    #[must_use]
    pub fn with_ttl_seconds(ttl_seconds: u64) -> Self {
        Self { ttl: Some(format!("{ttl_seconds}s")), expire_time: None }
    }

    /// Create a new request with TTL in minutes
    #[must_use]
    pub fn with_ttl_minutes(ttl_minutes: u64) -> Self {
        Self::with_ttl_seconds(ttl_minutes * 60)
    }

    /// Create a new request with TTL in hours
    #[must_use]
    pub fn with_ttl_hours(ttl_hours: u64) -> Self {
        Self::with_ttl_seconds(ttl_hours * 3600)
    }

    /// Create a new request that expires the cache at a fixed time
    #[must_use]
    pub const fn with_expire_time(expire_time: Timestamp) -> Self {
        Self { ttl: None, expire_time: Some(expire_time) }
    }
}

/// Response from listing cached contents
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ListCachedContentsResponse {
    /// List of cached contents
    #[serde(rename = "cachedContents", default)]
    pub cached_contents: Vec<CachedContent>,
    /// Token for next page of results
    #[serde(rename = "nextPageToken")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_page_token: Option<String>,
}

/// Usage metadata for cached content
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CacheUsageMetadata {
    /// Total token count for cached content
    pub total_token_count: i32,
    /// Number of text characters
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_count: Option<i32>,
    /// Number of images
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_count: Option<i32>,
    /// Length of cached video in seconds
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_duration_seconds: Option<i32>,
    /// Length of cached audio in seconds
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_duration_seconds: Option<i32>,
}

/// Reference to cached content for use in requests
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedContentRef {
    /// Name/ID of the cached content
    pub name: String,
}

impl CachedContentRef {
    /// Create a new cached content reference
    #[must_use]
    pub fn new<S: Into<String>>(cache_id: S) -> Self {
        Self { name: cache_id.into() }
    }

    /// Create from full resource name
    #[must_use]
    pub fn from_full_name<S: Into<String>>(full_name: S) -> Self {
        Self { name: full_name.into() }
    }
}

/// Cache API implementation
///
/// Methods that take a cache accept its full resource name, which
/// [`CachedContent::name`] holds after a create, or its bare ID. A bare ID is
/// looked up in the client's location. Prefer the full name, because
/// [`Self::create_cache`] puts the cache where the model is served, and that
/// can differ from the client's location.
pub struct CacheApi<'a> {
    client: &'a VertexClient,
}

impl<'a> CacheApi<'a> {
    /// Create a new cache API instance
    #[must_use]
    pub const fn new(client: &'a VertexClient) -> Self {
        Self { client }
    }

    /// Create a new cached content
    ///
    /// The cache is created in the location that the client uses for the
    /// cache's model, so that generation requests for that model can read it.
    ///
    /// The request is sent once, without retries, because every cache is billed
    /// until it expires. After a timeout, look for the cache with
    /// [`Self::list_caches_for_model`] and the same model before you try again.
    /// The other list methods can miss it, because they see only the client's
    /// own project.
    ///
    /// # Errors
    ///
    /// Returns an error when the cache has no model, building the request URL
    /// fails, or the API returns an unsuccessful response.
    pub async fn create_cache(&self, mut cached_content: CachedContent) -> Result<CachedContent> {
        let model = cached_content.model.as_deref().ok_or_else(|| {
            VertexError::configuration(
                "A cache needs the model it is for. Set it with CachedContent::with_model.",
            )
        })?;
        let (url, model) = self.collection_of_model(model)?;
        cached_content.model = Some(model);

        let request = CreateCachedContentRequest::new(cached_content);
        // A second POST could store, and bill, a second cache.
        let request = self.client.http_client().post(url).json(&request);
        let response = self.client.authorize(request).await?.send().await?;
        decode(response, "create cache").await
    }

    /// Get cached content by resource name or ID
    ///
    /// # Errors
    ///
    /// Returns an error when the cache cannot be fetched or the response cannot
    /// be parsed.
    pub async fn get_cache(&self, cache_id: &str) -> Result<CachedContent> {
        let url = self.cache_url(cache_id)?;
        let response = self.client.make_authenticated_get_request(&url).await?;
        decode(response, &format!("get cache {cache_id}")).await
    }

    /// Delete cached content by resource name or ID
    ///
    /// # Errors
    ///
    /// Returns an error when the deletion request fails or the service responds
    /// with a non-success status.
    pub async fn delete_cache(&self, cache_id: &str) -> Result<()> {
        let url = self.cache_url(cache_id)?;
        let response = self
            .client
            .authorize(self.client.http_client().delete(&url))
            .await?
            .send()
            .await
            .map_err(VertexError::Request)?;

        check_status(response, &format!("delete cache {cache_id}")).await.map(drop)
    }

    /// List cached contents in the client's location
    ///
    /// # Errors
    ///
    /// Returns an error when the list request fails or the response cannot be
    /// parsed successfully.
    pub async fn list_caches(
        &self,
        page_size: Option<i32>,
        page_token: Option<&str>,
    ) -> Result<ListCachedContentsResponse> {
        self.list_caches_in(self.client.location(), page_size, page_token).await
    }

    /// List cached contents where [`Self::create_cache`] puts those for a model
    ///
    /// This uses the project and location of a full model name, and otherwise the
    /// location that serves the model. The list also holds caches of other
    /// models there.
    ///
    /// # Errors
    ///
    /// Returns an error when the model name is invalid, the list request fails or
    /// the response cannot be parsed successfully.
    pub async fn list_caches_for_model(
        &self,
        model: &str,
        page_size: Option<i32>,
        page_token: Option<&str>,
    ) -> Result<ListCachedContentsResponse> {
        let (url, _) = self.collection_of_model(model)?;
        self.list(&url, page_size, page_token).await
    }

    /// List cached contents of the client's project in another location, such as
    /// `global`
    ///
    /// # Errors
    ///
    /// Returns an error when the list request fails or the response cannot be
    /// parsed successfully.
    pub async fn list_caches_in(
        &self,
        location: &str,
        page_size: Option<i32>,
        page_token: Option<&str>,
    ) -> Result<ListCachedContentsResponse> {
        let url = self.client.collection_url("v1", location, "cachedContents")?;
        self.list(&url, page_size, page_token).await
    }

    async fn list(
        &self,
        url: &str,
        page_size: Option<i32>,
        page_token: Option<&str>,
    ) -> Result<ListCachedContentsResponse> {
        let url = with_page_query(url, page_size, page_token)?;
        let response = self.client.make_authenticated_get_request(&url).await?;
        decode(response, "list caches").await
    }

    /// Update when a cached content expires
    ///
    /// Sends `expire_time` when the request holds one, and the TTL otherwise.
    ///
    /// # Errors
    ///
    /// Returns an error when the update call fails or the service returns a
    /// non-success status.
    pub async fn update_cache_ttl(
        &self,
        cache_id: &str,
        update_request: UpdateCachedContentRequest,
    ) -> Result<CachedContent> {
        // `ttl` and `expireTime` are one field in the API, so send only one.
        let (mask, body) = match update_request {
            UpdateCachedContentRequest { expire_time: Some(expire_time), .. } => {
                ("expireTime", UpdateCachedContentRequest::with_expire_time(expire_time))
            }
            request => ("ttl", request),
        };
        let url = self.cache_url(cache_id)?;
        let response = self
            .client
            .authorize(self.client.http_client().patch(&url))
            .await?
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .query(&[("updateMask", mask)])
            .json(&body)
            .send()
            .await
            .map_err(VertexError::Request)?;

        decode(response, &format!("update cache {cache_id}")).await
    }

    /// The URL of the caches for a model, and the model's full name.
    fn collection_of_model(&self, model: &str) -> Result<(String, String)> {
        let context = self.client.model_request_context(&ModelDescriptor::parse(model)?);
        let path = format!("/v1/{}/cachedContents", context.parent());
        let url = self.client.build_url_for_endpoint(&context.endpoint, &path);
        Ok((url, context.resource_path))
    }

    fn cache_url(&self, cache: &str) -> Result<String> {
        self.client.resource_url("v1", "cachedContents", cache)
    }
}

pub(crate) async fn check_status(response: Response, action: &str) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let error_text = response.text().await.unwrap_or_else(|_| "Unknown error".to_string());
    Err(VertexError::Api {
        message: format!("Failed to {action}: Status {status}: {error_text}"),
        code: status.to_string(),
    })
}

pub(crate) async fn decode<T: DeserializeOwned>(response: Response, action: &str) -> Result<T> {
    check_status(response, action).await?.json().await.map_err(VertexError::Request)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cached_content_creation() {
        let content = Content::user_text("Test content");
        let cached =
            CachedContent::new(vec![content]).with_display_name("Test Cache").with_ttl_hours(2);

        assert_eq!(cached.display_name, Some("Test Cache".to_string()));
        assert_eq!(cached.ttl, Some("7200s".to_string()));
        assert_eq!(cached.contents.len(), 1);
    }

    #[test]
    fn test_cached_content_from_text() {
        let cached = CachedContent::from_text("Hello, world!");
        assert_eq!(cached.contents.len(), 1);

        if let crate::types::Part::Text { text } = &cached.contents[0].parts[0] {
            assert_eq!(text, "Hello, world!");
        } else {
            panic!("Expected text part");
        }
    }

    #[test]
    fn test_ttl_helpers() {
        let cached = CachedContent::from_text("test").with_ttl_seconds(120);
        assert_eq!(cached.ttl, Some("120s".to_string()));

        let cached = CachedContent::from_text("test").with_ttl_minutes(5);
        assert_eq!(cached.ttl, Some("300s".to_string()));

        let cached = CachedContent::from_text("test").with_ttl_hours(1);
        assert_eq!(cached.ttl, Some("3600s".to_string()));
    }

    #[test]
    fn test_cache_id_extraction() {
        let mut cached = CachedContent::from_text("test");
        cached.name =
            Some("projects/test-project/locations/us-central1/cachedContents/abc123".to_string());

        assert_eq!(cached.cache_id(), Some("abc123".to_string()));
    }

    #[test]
    fn test_cached_content_ref() {
        let cache_ref = CachedContentRef::new("abc123");
        assert_eq!(cache_ref.name, "abc123");

        let cache_ref = CachedContentRef::from_full_name(
            "projects/test/locations/us-central1/cachedContents/def456",
        );
        assert_eq!(cache_ref.name, "projects/test/locations/us-central1/cachedContents/def456");
    }

    #[test]
    fn reads_documented_resource_without_input_only_fields() {
        let cached: CachedContent = serde_json::from_value(serde_json::json!({
            "name": "projects/123/locations/global/cachedContents/456",
            "model": "projects/123/locations/global/publishers/google/models/gemini-3.8-flash",
            "createTime": "2026-12-29T01:30:47.123456Z",
            "updateTime": "2026-12-29T01:30:47.123456Z",
            "expireTime": "2026-12-29T02:30:47.123456Z",
            "usageMetadata": {"totalTokenCount": 43130, "textCount": 153, "videoDurationSeconds": 60}
        }))
        .unwrap();
        assert!(cached.contents.is_empty());
        assert!(cached.model.unwrap().ends_with("models/gemini-3.8-flash"));
        let usage = cached.usage_metadata.unwrap();
        assert_eq!(usage.total_token_count, 43_130);
        assert_eq!(usage.video_duration_seconds, Some(60));

        let empty: ListCachedContentsResponse = serde_json::from_str("{}").unwrap();
        assert!(empty.cached_contents.is_empty());
    }

    #[test]
    fn omits_unset_fields_from_requests() {
        let cached = CachedContent { ttl: None, ..CachedContent::from_text("Guide") };
        assert_eq!(
            serde_json::to_value(cached).unwrap(),
            serde_json::json!({"contents": [{"role": "user", "parts": [{"text": "Guide"}]}]})
        );
        let expire_time: Timestamp = "2027-01-01T00:00:00Z".parse().unwrap();
        assert_eq!(
            serde_json::to_value(UpdateCachedContentRequest::with_expire_time(expire_time))
                .unwrap(),
            serde_json::json!({"expireTime": "2027-01-01T00:00:00Z"})
        );
    }

    #[test]
    fn test_update_request() {
        let update = UpdateCachedContentRequest::with_ttl_hours(3);
        assert_eq!(update.ttl, Some("10800s".to_string()));
    }
}
