//! Vertex AI client implementation

use crate::auth::{from_env, AuthProvider};
use crate::config::{endpoint_for_region, is_location, Config, DEFAULT_ANTHROPIC_LOCATION};
use crate::error::{Result, VertexError};
use crate::model_descriptor::ModelDescriptor;
use crate::model_info::{gemini_default_location, get_model_info};
use crate::models::{
    CountTokensRequest, CountTokensResponse, GenerateContentRequest, GenerateContentResponse,
    StreamingResponse,
};
use futures_util::stream::Stream;
use reqwest::{
    header, redirect::Policy, Client as HttpClient, RequestBuilder, Response, StatusCode,
};
use std::collections::HashMap;
use std::pin::Pin;
use tokio::time::{sleep, Duration};

/// Main Vertex AI client
pub struct VertexClient {
    project_id: String,
    location: String,
    http_client: HttpClient,
    auth_provider: Box<dyn AuthProvider>,
    base_url: String,
    request_timeout: Duration,
    max_retries: u32,
    publisher_locations: HashMap<String, String>,
    custom_base_url: bool,
    api_version: String,
}

#[derive(Debug, Clone)]
pub struct ModelRequestContext {
    pub endpoint: String,
    pub resource_path: String,
    pub relative_path: String,
}

impl ModelRequestContext {
    /// The `projects/{project}/locations/{location}` that holds the model.
    pub(crate) fn parent(&self) -> &str {
        let end = self.resource_path.match_indices('/').nth(3).map(|(index, _)| index);
        &self.resource_path[..end.unwrap_or(self.resource_path.len())]
    }

    /// The location that holds the model.
    pub(crate) fn location(&self) -> &str {
        self.parent().rsplit('/').next().unwrap_or_default()
    }
}

impl VertexClient {
    /// Create a new Vertex AI client from config
    ///
    /// # Errors
    ///
    /// Returns an error when authentication cannot be configured or the
    /// provided config fails validation.
    pub async fn new(config: Config) -> Result<Self> {
        let auth_provider = from_env()
            .await
            .map_err(|e| VertexError::Authentication { message: format!("{e:#}") })?;
        Self::with_config_and_auth_provider(config, auth_provider).await
    }

    /// Create a new Vertex AI client (legacy interface)
    ///
    /// # Errors
    ///
    /// Returns an error when authentication cannot be configured or the
    /// provided project/location pair is invalid.
    pub async fn new_legacy(project_id: &str, location: &str) -> Result<Self> {
        let auth_provider = from_env()
            .await
            .map_err(|e| VertexError::Authentication { message: format!("{e:#}") })?;
        Self::with_auth_provider(project_id, location, auth_provider).await
    }

    /// Create a client with a custom authentication provider
    ///
    /// # Errors
    ///
    /// Returns an error when the custom configuration fails validation or the
    /// client cannot be initialized.
    pub async fn with_auth_provider(
        project_id: &str,
        location: &str,
        auth_provider: Box<dyn AuthProvider>,
    ) -> Result<Self> {
        let config = Config {
            project_id: project_id.to_string(),
            region: location.to_string(),
            ..Config::default()
        };

        Self::with_config_and_auth_provider(config, auth_provider).await
    }

    /// Create a client from explicit config + auth provider
    ///
    /// # Errors
    ///
    /// Returns an error when the configuration validation fails or HTTP client
    /// construction encounters an error.
    pub async fn with_config_and_auth_provider(
        config: Config,
        auth_provider: Box<dyn AuthProvider>,
    ) -> Result<Self> {
        Self::build_with_auth(config, auth_provider).await
    }

    // Preserve the established async API even when the implementation is synchronous.
    #[allow(clippy::unused_async, clippy::unused_async_trait_impl)]
    async fn build_with_auth(
        mut config: Config,
        auth_provider: Box<dyn AuthProvider>,
    ) -> Result<Self> {
        config.publisher_locations = effective_publisher_locations(
            config.publisher_locations,
            Config::anthropic_location_override(),
        )?;
        if let Err(err) = config.validate() {
            return Err(VertexError::configuration(err.to_string()));
        }

        let request_timeout = Duration::from_secs(config.timeout_secs);
        let http_client = HttpClient::builder()
            .timeout(request_timeout)
            .user_agent(crate::user_agent())
            .no_proxy()
            // A redirect would repeat a billable call, or show it to another host.
            .redirect(Policy::none())
            .build()
            .map_err(VertexError::Request)?;

        let base_url = config.base_url();
        let default_endpoint = endpoint_for_region(&config.region);
        let custom_base_url =
            config.base_url_override.is_some() || !base_url.eq_ignore_ascii_case(&default_endpoint);

        Ok(Self {
            project_id: config.project_id.clone(),
            location: config.region.clone(),
            http_client,
            auth_provider,
            base_url,
            request_timeout,
            max_retries: config.max_retries,
            publisher_locations: config.publisher_locations,
            custom_base_url,
            api_version: config.api_version,
        })
    }

    /// Get the project ID
    #[must_use]
    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    /// Get the location
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    /// The configured version of the generation and token counting APIs.
    pub(crate) fn api_version(&self) -> &str {
        &self.api_version
    }

    pub(crate) const fn request_timeout(&self) -> Duration {
        self.request_timeout
    }

    pub(crate) fn model_request_context(
        &self,
        descriptor: &ModelDescriptor,
    ) -> ModelRequestContext {
        let model = descriptor.sibling(effective_model_name(descriptor));
        // A full resource name decides where to call the model.
        let location = descriptor.location().map_or_else(
            || self.location_for_model(model.publisher(), model.model()),
            ToString::to_string,
        );
        ModelRequestContext {
            endpoint: self.endpoint_for_location(&location),
            resource_path: model.resource_path(self.project_id(), &location),
            relative_path: model.relative_path(),
        }
    }

    /// Expose the computed endpoint/location for debugging and logging.
    #[must_use]
    pub fn context_for_model(&self, descriptor: &ModelDescriptor) -> ModelRequestContext {
        self.model_request_context(descriptor)
    }

    /// The location that the configuration sets for a publisher.
    pub(crate) fn publisher_location(&self, publisher: &str) -> Option<String> {
        self.publisher_locations.get(publisher).cloned()
    }

    /// The location that a full model name fixes, for calls that start work in
    /// the client's own project.
    ///
    /// The name must give the project as the client does. A request may leave the
    /// project out, so the service could not notice a number of another project.
    pub(crate) fn location_in_project<'a>(
        &self,
        descriptor: &'a ModelDescriptor,
    ) -> Result<Option<&'a str>> {
        match descriptor.project() {
            Some(other) if other != self.project_id() => Err(self.other_project(other)),
            _ => Ok(descriptor.location()),
        }
    }

    /// Refuse the registry name of a tuned model when its project is clearly not
    /// the client's.
    ///
    /// Vertex writes these names with the project's number, which only the service
    /// can match with a project ID. So the request has to send the full name.
    pub(crate) fn check_registry_project(&self, named: &str) -> Result<()> {
        let project = self.project_id();
        let is_number = |name: &str| name.bytes().all(|byte| byte.is_ascii_digit());
        if named == project || is_number(named) != is_number(project) {
            return Ok(());
        }
        Err(self.other_project(named))
    }

    fn other_project(&self, named: &str) -> VertexError {
        VertexError::configuration(format!(
            "The call runs in the client's project {}, but the model names {named}",
            self.project_id()
        ))
    }

    fn location_for_model(&self, publisher: &str, model: &str) -> String {
        if let Some(location) = self.publisher_location(publisher) {
            return location;
        }
        if is_multi_region(&self.location) {
            return self.location.to_ascii_lowercase();
        }

        default_model_location(publisher, model).unwrap_or(&self.location).to_string()
    }

    pub(crate) fn endpoint_for_location(&self, location: &str) -> String {
        if self.custom_base_url || location.eq_ignore_ascii_case(self.location()) {
            self.base_url.clone()
        } else {
            endpoint_for_region(location)
        }
    }

    #[allow(clippy::unused_self)]
    pub(crate) fn build_url_for_endpoint(&self, endpoint: &str, path: &str) -> String {
        format!("{endpoint}{path}")
    }

    /// Build the URL of a resource collection in one of the project's locations.
    pub(crate) fn collection_url(
        &self,
        version: &str,
        location: &str,
        collection: &str,
    ) -> Result<String> {
        let location = location.to_ascii_lowercase();
        check_location(&location)?;
        let endpoint = self.endpoint_for_location(&location);
        let project = self.project_id();
        Ok(format!("{endpoint}/{version}/projects/{project}/locations/{location}/{collection}"))
    }

    /// Build the URL of a resource given its full name or its bare ID.
    ///
    /// A bare ID is looked up in the client's location.
    pub(crate) fn resource_url(
        &self,
        version: &str,
        collection: &str,
        resource: &str,
    ) -> Result<String> {
        let resource = resource.trim();
        if !resource.contains('/') {
            check_path_segment(resource, "resource ID")?;
            let parent = self.collection_url(version, self.location(), collection)?;
            return Ok(format!("{parent}/{resource}"));
        }

        let ResourceName { location, .. } = ResourceName::parse(resource, collection)?;
        Ok(format!("{}/{version}/{resource}", self.endpoint_for_location(location)))
    }

    /// Get the HTTP client
    #[allow(clippy::missing_const_for_fn)]
    pub(crate) fn http_client(&self) -> &HttpClient {
        &self.http_client
    }

    /// Get the models API
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn models(&self) -> crate::api::models::ModelsApi<'_> {
        crate::api::models::ModelsApi::new(self)
    }

    /// Get the cache API
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn cache(&self) -> crate::cache::CacheApi<'_> {
        crate::cache::CacheApi::new(self)
    }

    /// Get the batch prediction jobs API
    #[must_use]
    pub const fn batch_jobs(&self) -> crate::batch::BatchJobsApi<'_> {
        crate::batch::BatchJobsApi::new(self)
    }

    /// Get the tuning jobs API
    #[must_use]
    pub const fn tuning_jobs(&self) -> crate::tuning::TuningJobsApi<'_> {
        crate::tuning::TuningJobsApi::new(self)
    }

    /// Add the credentials to a request.
    pub(crate) async fn authorize(&self, request: RequestBuilder) -> Result<RequestBuilder> {
        let request = request.bearer_auth(self.get_auth_token().await?);
        Ok(match self.auth_provider.quota_project().await {
            Some(project) => request.header("x-goog-user-project", project),
            None => request,
        })
    }

    /// Get an authentication token
    pub(crate) async fn get_auth_token(&self) -> Result<String> {
        self.auth_provider
            .get_token()
            .await
            .map_err(|e| VertexError::Authentication { message: format!("{e:#}") })
    }

    /// Make an authenticated request
    pub(crate) async fn make_authenticated_request<T: serde::Serialize + Sync>(
        &self,
        url: &str,
        payload: &T,
    ) -> Result<Response> {
        self.make_authenticated_request_with_headers(url, payload, &[]).await
    }

    /// Make an authenticated request with additional headers.
    pub(crate) async fn make_authenticated_request_with_headers<T: serde::Serialize + Sync>(
        &self,
        url: &str,
        payload: &T,
        extra_headers: &[(String, String)],
    ) -> Result<Response> {
        let url = url.to_owned();
        self.send_with_retry(|| {
            let url = url.clone();
            let extra_headers = extra_headers.to_vec();
            async move {
                let mut request_builder = self
                    .authorize(self.http_client.post(&url))
                    .await?
                    .header(header::CONTENT_TYPE, "application/json");

                for (key, value) in &extra_headers {
                    request_builder = request_builder.header(key, value);
                }

                let response =
                    request_builder.json(payload).send().await.map_err(VertexError::Request)?;

                Ok(response)
            }
        })
        .await
    }

    /// Make an authenticated GET request
    pub(crate) async fn make_authenticated_get_request(&self, url: &str) -> Result<Response> {
        let url = url.to_owned();
        self.send_with_retry(|| {
            let url = url.clone();
            async move {
                let response = self
                    .authorize(self.http_client.get(&url))
                    .await?
                    .header(header::CONTENT_TYPE, "application/json")
                    .send()
                    .await
                    .map_err(VertexError::Request)?;

                Ok(response)
            }
        })
        .await
    }

    /// Build the full URL for an API endpoint
    pub(crate) fn build_url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    /// Generate content
    ///
    /// # Errors
    ///
    /// Returns an error when the request fails or the response body cannot be
    /// parsed as either success or structured error.
    pub async fn generate_content(
        &self,
        model: &str,
        request: &GenerateContentRequest,
    ) -> Result<GenerateContentResponse> {
        self.generate_content_impl(model, request).await
    }

    /// Stream generate content
    ///
    /// # Errors
    ///
    /// Returns an error when the SSE request cannot be established or yields a
    /// non-success status.
    pub async fn stream_generate_content(
        &self,
        model: &str,
        request: &GenerateContentRequest,
    ) -> Result<Pin<Box<dyn Stream<Item = Result<StreamingResponse>> + Send>>> {
        // Delegate to the proper SSE streaming implementation
        self.stream_generate_content_impl(model, request).await
    }

    /// Count tokens
    ///
    /// # Errors
    ///
    /// Returns an error when the count request fails or the response cannot be
    /// parsed.
    pub async fn count_tokens(
        &self,
        model: &str,
        request: &CountTokensRequest,
    ) -> Result<CountTokensResponse> {
        let descriptor = ModelDescriptor::parse(model)?;
        let context = self.model_request_context(&descriptor);
        let path = format!("/{}/{}:countTokens", self.api_version, context.resource_path);
        let url = self.build_url_for_endpoint(&context.endpoint, &path);

        let response = self.make_authenticated_request(&url, request).await?;

        if response.status().is_success() {
            let result =
                response.json::<CountTokensResponse>().await.map_err(VertexError::Request)?;
            Ok(result)
        } else {
            let status = response.status();
            let error_text = response.text().await.unwrap_or_else(|_| "Unknown error".to_string());
            Err(VertexError::Api {
                message: format!("Status {status}: {error_text}"),
                code: status.to_string(),
            })
        }
    }

    pub(crate) async fn send_with_retry<F, Fut>(&self, mut send: F) -> Result<Response>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = Result<Response>>,
    {
        let mut retries = 0u32;
        loop {
            let response = send().await?;

            if response.status().is_success() {
                return Ok(response);
            }

            if retries >= self.max_retries || !Self::is_retryable_status(response.status()) {
                return Ok(response);
            }

            let delay = Self::retry_delay(&response, retries + 1);
            drop(response);
            retries += 1;
            sleep(delay).await;
        }
    }

    fn retry_delay(response: &Response, attempt: u32) -> Duration {
        if let Some(retry_after) = response.headers().get(header::RETRY_AFTER) {
            if let Ok(value) = retry_after.to_str() {
                if let Ok(seconds) = value.parse::<u64>() {
                    return Duration::from_secs(seconds);
                }
            }
        }

        let capped_attempt = attempt.saturating_sub(1).min(5);
        let multiplier = 1u64 << capped_attempt;
        let millis = 500 * multiplier;
        Duration::from_millis(millis).min(Duration::from_secs(10))
    }

    #[allow(clippy::missing_const_for_fn)]
    fn is_retryable_status(status: StatusCode) -> bool {
        matches!(
            status,
            StatusCode::TOO_MANY_REQUESTS
                | StatusCode::INTERNAL_SERVER_ERROR
                | StatusCode::BAD_GATEWAY
                | StatusCode::SERVICE_UNAVAILABLE
                | StatusCode::GATEWAY_TIMEOUT
        )
    }
}

/// Builder for creating a `VertexClient`
pub struct VertexClientBuilder {
    config: Config,
    auth_provider: Option<Box<dyn AuthProvider>>,
}

impl VertexClientBuilder {
    /// Create a new builder from config
    #[must_use]
    pub fn from_config(config: Config) -> Self {
        Self { config, auth_provider: None }
    }

    /// Create a new builder (legacy interface)
    #[must_use]
    pub fn new(project_id: &str, location: &str) -> Self {
        let config = Config {
            project_id: project_id.to_string(),
            region: location.to_string(),
            ..Default::default()
        };

        Self { config, auth_provider: None }
    }

    /// Set custom authentication provider
    #[must_use]
    pub fn with_auth_provider(mut self, provider: Box<dyn AuthProvider>) -> Self {
        self.auth_provider = Some(provider);
        self
    }

    /// Build the client
    ///
    /// # Errors
    ///
    /// Returns an error when the underlying client initialization fails.
    pub async fn build(self) -> Result<VertexClient> {
        if let Some(auth_provider) = self.auth_provider {
            VertexClient::with_config_and_auth_provider(self.config, auth_provider).await
        } else {
            VertexClient::new(self.config).await
        }
    }
}

/// The parts of `projects/{project}/locations/{location}/{collection}/{id}`.
pub(crate) struct ResourceName<'a> {
    pub project: &'a str,
    pub location: &'a str,
    pub id: &'a str,
}

impl<'a> ResourceName<'a> {
    /// Split the full name of a resource in `collection` and check each part.
    pub(crate) fn parse(name: &'a str, collection: &str) -> Result<Self> {
        let segments: Vec<&str> = name.split('/').collect();
        let project_resource = match segments[..] {
            ["projects", project, "locations", location, kind, id] if kind == collection => {
                Some(Self { project, location, id })
            }
            _ => None,
        };
        let resource = project_resource.ok_or_else(|| {
            VertexError::configuration(format!(
                "Expected projects/*/locations/*/{collection}/*, got {name}"
            ))
        })?;
        // Domain-scoped project IDs look like `example.com:project`.
        check_path_segment(&resource.project.replacen(':', "-", 1), "project")?;
        check_location(resource.location)?;
        check_path_segment(resource.id, "resource ID")?;
        Ok(resource)
    }
}

/// Reject a value that would change the request's host or path.
fn check_location(location: &str) -> Result<()> {
    if is_location(location) && !location.is_empty() {
        Ok(())
    } else {
        Err(VertexError::configuration(format!("Invalid location: {location:?}")))
    }
}

/// Reject a value that would change the request path when put into a URL.
pub(crate) fn check_path_segment(segment: &str, label: &str) -> Result<()> {
    let valid = segment.bytes().any(|byte| byte != b'.')
        && segment.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.@".contains(&byte));
    if valid {
        Ok(())
    } else {
        Err(VertexError::configuration(format!("Invalid {label}: {segment:?}")))
    }
}

/// Add encoded `pageSize` and `pageToken` parameters to a list URL.
pub(crate) fn with_page_query(
    url: &str,
    page_size: Option<i32>,
    page_token: Option<&str>,
) -> Result<String> {
    let mut url = reqwest::Url::parse(url)
        .map_err(|err| VertexError::configuration(format!("Invalid request URL: {err}")))?;
    if let Some(size) = page_size {
        url.query_pairs_mut().append_pair("pageSize", &size.to_string());
    }
    if let Some(token) = page_token {
        url.query_pairs_mut().append_pair("pageToken", token);
    }
    Ok(url.into())
}

/// Bring the locations into the form that the client uses.
///
/// Names and locations are lowercase, and empty locations count as not set. The
/// environment only fills a gap.
fn effective_publisher_locations(
    configured: HashMap<String, String>,
    anthropic_fallback: Option<String>,
) -> Result<HashMap<String, String>> {
    let mut locations = HashMap::new();
    for (publisher, location) in configured {
        let publisher = publisher.trim().to_ascii_lowercase();
        let location = location.trim().to_ascii_lowercase();
        if location.is_empty() {
            continue;
        }
        let other = locations.insert(publisher.clone(), location.clone());
        if other.is_some_and(|other| other != location) {
            return Err(VertexError::configuration(format!(
                "publisher_locations names {publisher} twice, with different locations"
            )));
        }
    }
    if let Some(location) = anthropic_fallback {
        locations.entry("anthropic".to_string()).or_insert_with(|| location.to_ascii_lowercase());
    }
    Ok(locations)
}

fn default_model_location(publisher: &str, model: &str) -> Option<&'static str> {
    match publisher.to_ascii_lowercase().as_str() {
        "anthropic" => Some(DEFAULT_ANTHROPIC_LOCATION),
        "google" => gemini_default_location(model),
        _ => None,
    }
}

pub(crate) fn effective_model_name(descriptor: &ModelDescriptor) -> String {
    let raw_model = descriptor.model().trim();
    let relative_path = descriptor.relative_path();
    let publisher_prefix = format!("publishers/{}/models/", descriptor.publisher());
    let canonical_model = get_model_info(&relative_path)
        .or_else(|| {
            (descriptor.publisher() == "anthropic")
                .then(|| get_model_info(&normalize_model_key(raw_model)))
                .flatten()
        })
        .and_then(|info| info.canonical_id.strip_prefix(&publisher_prefix))
        .filter(|model| {
            descriptor.publisher() == "anthropic"
                || normalize_model_key(model) == normalize_model_key(raw_model)
        });

    if let Some((_, version)) = raw_model.split_once('@') {
        return canonical_model
            .map_or_else(|| raw_model.to_string(), |model| format!("{model}@{version}"));
    }

    let model = canonical_model.unwrap_or(raw_model);
    if descriptor.publisher() == "anthropic" {
        if let Some(version) = anthropic_model_version(model) {
            return format!("{model}@{version}");
        }
    }
    model.to_string()
}

fn anthropic_model_version(model: &str) -> Option<&'static str> {
    match model {
        "claude-sonnet-4-5" => Some("20250929"),
        "claude-opus-4-5" => Some("20251101"),
        "claude-opus-4-1" => Some("20250805"),
        "claude-sonnet-4" | "claude-opus-4" => Some("20250514"),
        _ => None,
    }
}

pub(crate) const fn is_multi_region(location: &str) -> bool {
    location.eq_ignore_ascii_case("us") || location.eq_ignore_ascii_case("eu")
}

fn normalize_model_key(model_name: &str) -> String {
    let cleaned = model_name.trim().to_ascii_lowercase().replace('.', "-");
    if let Some((head, _)) = cleaned.split_once('@') {
        head.to_string()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::AuthProvider;
    use async_trait::async_trait;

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

    async fn build_test_client() -> VertexClient {
        let config = Config {
            project_id: "test-project".to_string(),
            region: "us-central1".to_string(),
            ..Config::default()
        };

        VertexClient::with_config_and_auth_provider(config, Box::new(TestAuthProvider))
            .await
            .expect("vertex client")
    }

    #[tokio::test]
    async fn a_full_model_name_keeps_its_project_and_location() {
        let client = build_test_client().await;
        for name in [
            "projects/other/locations/europe-west4/publishers/google/models/gemini-3.8-flash",
            "projects/example.com:other/locations/us-east5/publishers/anthropic/models/claude-sonnet-4-6",
        ] {
            let context = client.context_for_model(&ModelDescriptor::parse(name).unwrap());
            assert_eq!(context.resource_path, name);
            let location = name.split('/').nth(3).unwrap();
            assert_eq!(context.endpoint, format!("https://{location}-aiplatform.googleapis.com"));
        }
    }

    #[tokio::test]
    async fn a_tuned_model_is_called_where_its_endpoint_is() {
        let client = build_test_client().await;
        let name = "projects/123/locations/europe-west4/endpoints/456";
        let context = client.context_for_model(&ModelDescriptor::parse(name).unwrap());
        assert_eq!(context.endpoint, "https://europe-west4-aiplatform.googleapis.com");
        assert_eq!(context.resource_path, name);
        assert_eq!(context.parent(), "projects/123/locations/europe-west4");
    }

    #[tokio::test]
    async fn haiku_45_models_use_global_location() {
        let client = build_test_client().await;
        let descriptor =
            ModelDescriptor::parse("publishers/anthropic/models/claude-haiku-4-5").unwrap();
        let context = client.model_request_context(&descriptor);

        assert_eq!(
            context.resource_path,
            "projects/test-project/locations/global/publishers/anthropic/models/claude-haiku-4-5"
        );
    }

    #[tokio::test]
    async fn sonnet_45_models_use_global_location_and_version() {
        let client = build_test_client().await;
        let descriptor =
            ModelDescriptor::parse("publishers/anthropic/models/claude-sonnet-4-5").unwrap();
        let context = client.model_request_context(&descriptor);

        assert_eq!(
            context.resource_path,
            "projects/test-project/locations/global/publishers/anthropic/models/claude-sonnet-4-5@20250929"
        );
        assert_eq!(context.relative_path, "publishers/anthropic/models/claude-sonnet-4-5@20250929");
    }

    #[tokio::test]
    async fn current_gemini_3_models_use_global_location() {
        let client = build_test_client().await;
        for model in [
            "gemini-3-pro-preview",
            "gemini-3-flash-preview",
            "gemini-3.1-pro-preview",
            "gemini-3.1-flash-lite",
            "gemini-3.1-flash-lite-preview",
            "gemini-3.5-flash",
            "gemini-3.5-flash-lite",
            "gemini-3.6-flash",
        ] {
            let model_path = format!("publishers/google/models/{model}");
            let descriptor = ModelDescriptor::parse(&model_path).unwrap();
            let context = client.model_request_context(&descriptor);

            assert_eq!(
                context.resource_path,
                format!("projects/test-project/locations/global/publishers/google/models/{model}")
            );
        }
    }

    #[test]
    fn anthropic_version_override_adds_release_tag() {
        let descriptor =
            ModelDescriptor::parse("publishers/anthropic/models/claude-sonnet-4-5").unwrap();
        assert_eq!(effective_model_name(&descriptor), "claude-sonnet-4-5@20250929");
    }

    #[test]
    fn anthropic_version_override_respects_existing_tag() {
        let descriptor = ModelDescriptor::parse(
            "projects/demo/locations/global/publishers/anthropic/models/claude-sonnet-4-5@20250929",
        )
        .unwrap();
        assert_eq!(effective_model_name(&descriptor), "claude-sonnet-4-5@20250929");
    }

    #[test]
    fn anthropic_version_override_adds_opus_45_release_tag() {
        let descriptor =
            ModelDescriptor::parse("publishers/anthropic/models/claude-opus-4-5").unwrap();
        assert_eq!(effective_model_name(&descriptor), "claude-opus-4-5@20251101");
    }

    #[test]
    fn opus_46_uses_bare_id_no_version_suffix() {
        let descriptor =
            ModelDescriptor::parse("publishers/anthropic/models/claude-opus-4-6").unwrap();
        assert_eq!(effective_model_name(&descriptor), "claude-opus-4-6");
    }

    #[test]
    fn sonnet_46_uses_bare_id_no_version_suffix() {
        let descriptor =
            ModelDescriptor::parse("publishers/anthropic/models/claude-sonnet-4-6").unwrap();
        assert_eq!(effective_model_name(&descriptor), "claude-sonnet-4-6");
    }

    #[test]
    fn latest_claude_models_keep_bare_ids() {
        for model in [
            "claude-opus-4-7",
            "claude-opus-4-8",
            "claude-sonnet-5",
            "claude-fable-5",
            "claude-opus-5",
        ] {
            let descriptor = ModelDescriptor::parse(model).unwrap();
            assert_eq!(effective_model_name(&descriptor), model);
        }
    }

    #[test]
    fn opus_41_gets_version_suffix() {
        let descriptor =
            ModelDescriptor::parse("publishers/anthropic/models/claude-opus-4-1").unwrap();
        assert_eq!(effective_model_name(&descriptor), "claude-opus-4-1@20250805");
    }

    #[test]
    fn sonnet_4_and_opus_4_get_version_suffix() {
        let s4 = ModelDescriptor::parse("publishers/anthropic/models/claude-sonnet-4").unwrap();
        assert_eq!(effective_model_name(&s4), "claude-sonnet-4@20250514");

        let o4 = ModelDescriptor::parse("publishers/anthropic/models/claude-opus-4").unwrap();
        assert_eq!(effective_model_name(&o4), "claude-opus-4@20250514");
    }

    #[tokio::test]
    async fn latest_claude_models_and_short_aliases_use_global_location() {
        let client = build_test_client().await;

        for (model, expected) in [
            ("claude-opus-4-7", "claude-opus-4-7"),
            ("opus-4-7", "claude-opus-4-7"),
            ("opus-4-8", "claude-opus-4-8"),
            ("sonnet-5", "claude-sonnet-5"),
            ("fable-5", "claude-fable-5"),
            ("opus-5", "claude-opus-5"),
            ("sonnet-5.5", "claude-sonnet-5-5"),
            ("claude-opus-5-5", "claude-opus-5-5"),
            ("haiku-55", "claude-haiku-5-5"),
            ("fable-5.2", "claude-fable-5-2"),
            ("mythos-5.2", "claude-mythos-5-2"),
            ("opus-5.6", "claude-opus-5-6"),
            ("claude-sonnet-5-6", "claude-sonnet-5-6"),
            ("claude-opus-9", "claude-opus-9"),
        ] {
            let descriptor = ModelDescriptor::parse(model).unwrap();
            let context = client.model_request_context(&descriptor);

            assert_eq!(descriptor.publisher(), "anthropic");
            assert_eq!(
                context.resource_path,
                format!(
                    "projects/test-project/locations/global/publishers/anthropic/models/{expected}"
                )
            );
            assert!(!context.relative_path.contains('@'));
        }
    }

    #[tokio::test]
    async fn explicit_claude_locations_win() {
        for (location, expected) in [
            ("us", "us"),
            ("europe-west1", "europe-west1"),
            ("us-east5", "us-east5"),
            ("", "global"),
        ] {
            let mut config = Config { project_id: "test-project".into(), ..Config::default() };
            config.publisher_locations.insert("anthropic".into(), location.into());
            let client =
                VertexClient::with_config_and_auth_provider(config, Box::new(TestAuthProvider))
                    .await
                    .unwrap();
            let descriptor = ModelDescriptor::parse("claude-sonnet-4-6").unwrap();
            let context = client.model_request_context(&descriptor);
            assert_eq!(context.resource_path.split('/').nth(3), Some(expected));
        }
    }

    #[test]
    fn publisher_locations_are_brought_into_one_form() {
        let locations = |entries: &[(&str, &str)], fallback: Option<&str>| {
            let entries = entries.iter().map(|(p, l)| ((*p).to_string(), (*l).to_string()));
            effective_publisher_locations(entries.collect(), fallback.map(ToString::to_string))
        };
        let both = locations(&[(" Anthropic", "EU "), ("google", "")], Some("us-east5")).unwrap();
        assert_eq!(both, HashMap::from([("anthropic".to_string(), "eu".to_string())]));
        let filled = locations(&[("anthropic", " ")], Some("US")).unwrap();
        assert_eq!(filled["anthropic"], "us");
        assert!(locations(&[("anthropic", "eu"), ("Anthropic", "us")], None).is_err());
        assert!(locations(&[("anthropic", "eu"), ("Anthropic", "EU")], None).is_ok());
    }

    #[tokio::test]
    async fn names_cannot_change_the_host_or_the_method() {
        for location in ["evil.example/", "a@b", "a.b", "a_b"] {
            let auth = Box::new(TestAuthProvider);
            assert!(VertexClient::with_auth_provider("p", location, auth).await.is_err());
            let mut config = Config { project_id: "p".into(), ..Config::default() };
            config.publisher_locations.insert("google".into(), location.into());
            let auth = Box::new(TestAuthProvider);
            assert!(VertexClient::with_config_and_auth_provider(config, auth).await.is_err());
            let name = format!("projects/p/locations/{location}/publishers/google/models/m");
            assert!(ModelDescriptor::parse(&name).is_err(), "{name}");
        }
        for model in [
            "google/veo-3.1:predictLongRunning?x=",
            "models/..",
            "publishers/google/models/x/../y",
            "publishers/a b/models/x",
        ] {
            assert!(ModelDescriptor::parse(model).is_err(), "{model}");
        }
        let model = ModelDescriptor::parse("publishers/Anthropic/models/claude-opus-5").unwrap();
        assert_eq!(model.publisher(), "anthropic");
    }

    #[tokio::test]
    #[allow(clippy::significant_drop_tightening)]
    async fn calls_do_not_follow_redirects() {
        let mut server = mockito::Server::new_async().await;
        let redirect = server
            .mock("POST", "/start")
            .with_status(307)
            .with_header("location", "/elsewhere")
            .create_async()
            .await;
        let elsewhere = server.mock("POST", "/elsewhere").expect(0).create_async().await;
        let client = build_test_client().await;
        let url = format!("{}/start", server.url());
        let response = client.make_authenticated_request(&url, &"prompt").await.unwrap();
        assert_eq!(response.status(), StatusCode::TEMPORARY_REDIRECT);
        redirect.assert_async().await;
        elsewhere.assert_async().await;
    }

    #[tokio::test]
    async fn a_tuned_model_may_name_its_project_by_number() {
        let mut client = build_test_client().await;
        for (own, named, is_allowed) in [
            ("my-project", "my-project", true),
            ("my-project", "987654", true),
            ("987654", "my-project", true),
            ("my-project", "other-project", false),
            ("987654", "123456", false),
        ] {
            client.project_id = own.to_string();
            assert_eq!(client.check_registry_project(named).is_ok(), is_allowed, "{own} {named}");
        }
    }

    #[tokio::test]
    async fn gemini_models_missing_from_the_catalog_use_global_location() {
        let client = build_test_client().await;
        for (model, location) in [
            ("gemini-4-hydrogen", "global"),
            ("gemini-5-anything", "global"),
            ("gemini-argon-next", "global"),
            ("gemini-9-live", "us-central1"),
            ("gemini-embedding-9", "us-central1"),
            ("gemini-2.5-pro-tts", "us-central1"),
            ("my-tuned-model", "us-central1"),
        ] {
            let context = client.model_request_context(&ModelDescriptor::parse(model).unwrap());
            assert_eq!(context.resource_path.split('/').nth(3), Some(location), "{model}");
        }
    }

    #[tokio::test]
    async fn current_models_keep_configured_multi_region() {
        let config = Config {
            project_id: "test-project".to_string(),
            region: "eu".to_string(),
            ..Config::default()
        };
        let client =
            VertexClient::with_config_and_auth_provider(config, Box::new(TestAuthProvider))
                .await
                .unwrap();
        for (input, publisher, id) in [
            ("gemini-3-8-flash", "google", "gemini-3.8-flash"),
            ("claude-sonnet-5-5", "anthropic", "claude-sonnet-5-5"),
            ("gemini-3.8-live", "google", "gemini-3.8-live"),
        ] {
            let descriptor = ModelDescriptor::parse(input).unwrap();
            let context = client.context_for_model(&descriptor);
            assert_eq!(context.endpoint, "https://aiplatform.eu.rep.googleapis.com");
            assert_eq!(
                context.resource_path,
                format!("projects/test-project/locations/eu/publishers/{publisher}/models/{id}")
            );
        }
    }

    #[test]
    fn normalize_model_key_unifies_variants() {
        assert_eq!(normalize_model_key("claude-haiku-4-5@20251001"), "claude-haiku-4-5");
        assert_eq!(normalize_model_key("haiku-4.5"), "haiku-4-5");
        assert_eq!(normalize_model_key("  HAIKU-45  "), "haiku-45");
    }

    #[test]
    fn catalog_detects_legacy_gemini_global_model() {
        assert_eq!(gemini_default_location("gemini-3-pro-preview"), Some("global"));
        assert_eq!(gemini_default_location("gemini-2.5-pro"), None);
    }
}
