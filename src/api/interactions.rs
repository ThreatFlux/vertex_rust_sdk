//! Gemini Enterprise Agent Platform Interactions API.

use std::pin::Pin;

use eventsource_stream::Eventsource;
use futures_util::{future, Stream, StreamExt};
use reqwest::{Response, Url};
use serde_json::{json, Value};

use crate::client::{is_multi_region, VertexClient};
use crate::error::{ApiError, Result, VertexError};
use crate::model_descriptor::ModelDescriptor;

/// Events of an interaction, as JSON.
pub type InteractionStream = Pin<Box<dyn Stream<Item = Result<Value>> + Send>>;

impl VertexClient {
    /// Create a synchronous or background interaction.
    ///
    /// Pass the documented v1beta1 Interactions API JSON body, including the model ID
    /// and input. For background execution, set `"background": true` and use
    /// the returned `id` with [`Self::get_interaction`] to poll for the result.
    /// Gemini Omni and Lyria 3 use this API for video and music generation.
    /// For long synchronous generations, set the client request timeout to cover
    /// the generation.
    ///
    /// Interactions run in the location that `publisher_locations` sets for
    /// `google`, otherwise in the client's location when that is `us` or `eu`,
    /// and otherwise in `global`, whatever region the client has.
    ///
    /// # Errors
    ///
    /// Returns an error for streaming requests, which
    /// [`Self::create_interaction_stream`] takes, when a full model name gives
    /// another project or location, or when authentication, the HTTP call, or
    /// decoding the JSON response fails.
    pub async fn create_interaction(&self, request: &Value) -> Result<Value> {
        if request.get("stream").and_then(Value::as_bool) == Some(true) {
            return Err(VertexError::configuration(
                "Use create_interaction_stream for streaming requests",
            ));
        }

        let response = self.post_interaction(request).await?;
        decode_interaction(response).await
    }

    /// Create an interaction and stream its events.
    ///
    /// Takes the same JSON body as [`Self::create_interaction`] and turns
    /// streaming on. Each item is an event as JSON, whose `event_type` is
    /// `interaction.created`, `interaction.status_update`, `step.start`,
    /// `step.delta`, `step.stop`, `interaction.completed`, or `error`. Keep the
    /// interaction's `id` and the last `event_id` to continue a broken stream
    /// with [`Self::stream_interaction`].
    ///
    /// # Errors
    ///
    /// Returns an error when the body is not a JSON object, or when
    /// authentication or the HTTP call fails.
    pub async fn create_interaction_stream(&self, request: &Value) -> Result<InteractionStream> {
        let mut request = request.clone();
        request
            .as_object_mut()
            .ok_or_else(|| VertexError::configuration("Expected an Interactions JSON object"))?
            .insert("stream".to_string(), Value::Bool(true));
        interaction_events(self.post_interaction(&request).await?).await
    }

    /// Stream the events of an existing interaction.
    ///
    /// Pass the `event_id` of the last event you received to continue after it,
    /// or `None` to start from the beginning.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid ID, or when authentication or the HTTP
    /// call fails.
    pub async fn stream_interaction(
        &self,
        id: &str,
        last_event_id: Option<&str>,
    ) -> Result<InteractionStream> {
        let mut url = self.interaction_url(id, None)?;
        url.query_pairs_mut().append_pair("stream", "true");
        if let Some(event_id) = last_event_id {
            url.query_pairs_mut().append_pair("last_event_id", event_id);
        }
        interaction_events(self.make_authenticated_get_request(url.as_str()).await?).await
    }

    /// Cancel a background interaction that is still running.
    ///
    /// Returns the interaction in its new state.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid ID, or when the HTTP call or JSON
    /// decoding fails.
    pub async fn cancel_interaction(&self, id: &str) -> Result<Value> {
        let url = self.interaction_url(id, Some("cancel"))?;
        let response = self.make_authenticated_request(url.as_str(), &json!({})).await?;
        decode_interaction(response).await
    }

    /// Delete a stored interaction.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid ID, or when the HTTP call fails.
    pub async fn delete_interaction(&self, id: &str) -> Result<()> {
        let url = self.interaction_url(id, None)?;
        let response = self.authorize(self.http_client().delete(url)).await?.send().await?;
        check_interaction(response).await.map(drop)
    }

    /// Retrieve an interaction by the `id` returned when it was created.
    ///
    /// Use the same client location as the create call. A background interaction
    /// reports its current state in the response's `status` field.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid ID or URL, or when the HTTP call or JSON
    /// decoding fails.
    pub async fn get_interaction(&self, id: &str) -> Result<Value> {
        let url = self.interaction_url(id, None)?;
        let response = self.make_authenticated_get_request(url.as_str()).await?;
        decode_interaction(response).await
    }

    async fn post_interaction(&self, request: &Value) -> Result<Response> {
        let model = request.get("model").and_then(Value::as_str).unwrap_or_default();
        if model.starts_with("projects/") {
            let descriptor = ModelDescriptor::parse(model)?;
            let location = self.interactions_location();
            let named = self.location_in_project(&descriptor)?;
            if named.is_some_and(|named| !named.eq_ignore_ascii_case(&location)) {
                return Err(VertexError::configuration(format!(
                    "Interactions run in {location}, but the model is {model}. \
                     Set publisher_locations for google, or pass the short model ID."
                )));
            }
        }
        // Creating an interaction may start a billable job. Send the POST once
        // because the API does not expose an idempotency key for this operation.
        let post = self.http_client().post(self.interactions_url()).json(request);
        Ok(self.authorize(post).await?.send().await?)
    }

    fn interaction_url(&self, id: &str, action: Option<&str>) -> Result<Url> {
        // Tabs and line breaks would vanish from the URL.
        if matches!(id, "" | "." | "..") || id.contains(char::is_control) {
            return Err(VertexError::configuration("Invalid interaction ID"));
        }
        let mut url = Url::parse(&self.interactions_url()).map_err(|err| {
            VertexError::configuration(format!("Invalid interactions URL: {err}"))
        })?;
        url.path_segments_mut()
            .map_err(|()| VertexError::configuration("Interactions URL must have a base path"))?
            .push(id)
            .extend(action);
        Ok(url)
    }

    fn interactions_url(&self) -> String {
        let location = self.interactions_location();
        let endpoint = self.endpoint_for_location(&location);
        let project = self.project_id();
        format!("{endpoint}/v1beta1/projects/{project}/locations/{location}/interactions")
    }

    fn interactions_location(&self) -> String {
        self.publisher_location("google").unwrap_or_else(|| {
            let location = self.location().to_ascii_lowercase();
            if is_multi_region(&location) {
                location
            } else {
                "global".to_string()
            }
        })
    }
}

async fn interaction_events(response: Response) -> Result<InteractionStream> {
    let events = check_interaction(response)
        .await?
        .bytes_stream()
        .eventsource()
        .take_while(|event| {
            future::ready(!matches!(event, Ok(event) if event.data.trim() == "[DONE]"))
        })
        .filter(|event| future::ready(!matches!(event, Ok(event) if event.data.trim().is_empty())))
        .map(|event| {
            let event = event.map_err(|err| VertexError::streaming(err.to_string()))?;
            Ok(serde_json::from_str(&event.data)?)
        });
    Ok(Box::pin(events))
}

async fn decode_interaction(response: Response) -> Result<Value> {
    check_interaction(response).await?.json().await.map_err(VertexError::Request)
}

async fn check_interaction(response: Response) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body = response.text().await?;
    let error = serde_json::from_str::<ApiError>(&body)
        .map_or_else(|_| VertexError::http(status.as_u16(), body), VertexError::from);
    Err(error)
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use mockito::{Matcher, Server};

    use super::*;
    use crate::auth::AuthProvider;
    use crate::config::Config;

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

    #[tokio::test]
    #[allow(clippy::significant_drop_tightening)]
    async fn creates_and_polls_an_omni_background_interaction() {
        let mut server = Server::new_async().await;
        let path = "/v1beta1/projects/test-project/locations/global/interactions";
        let request = json!({
            "model": "gemini-omni-1.2-flash",
            "input": [{"type": "text", "text": "A bird in flight"}],
            "background": true,
            "response_format": [{
                "type": "video",
                "duration": "5s",
                "delivery": "uri",
                "gcs_uri": "gs://test-bucket/videos/"
            }],
            "generation_config": {"video_config": {"task": "text_to_video"}}
        });
        let create = server
            .mock("POST", path)
            .match_header("authorization", "Bearer test-token")
            .match_body(Matcher::Json(request.clone()))
            .with_status(200)
            .with_body(r#"{"id":"interaction-123","status":"in_progress"}"#)
            .create_async()
            .await;
        let get_path = format!("{path}/interaction-123");
        let get = server
            .mock("GET", get_path.as_str())
            .match_header("authorization", "Bearer test-token")
            .with_status(200)
            .with_body(
                json!({
                    "id": "interaction-123",
                    "status": "completed",
                    "steps": [{
                        "type": "model_output",
                        "content": [{
                            "type": "video",
                            "mime_type": "video/mp4",
                            "uri": "gs://test-bucket/videos/bird.mp4"
                        }]
                    }]
                })
                .to_string(),
            )
            .create_async()
            .await;
        let config = Config {
            project_id: "test-project".to_string(),
            region: "us-central1".to_string(),
            base_url_override: Some(server.url()),
            ..Config::default()
        };
        let client =
            VertexClient::with_config_and_auth_provider(config, Box::new(TestAuthProvider))
                .await
                .unwrap();

        let submitted = client.create_interaction(&request).await.unwrap();
        assert_eq!(submitted["status"], "in_progress");
        let completed = client.get_interaction(submitted["id"].as_str().unwrap()).await.unwrap();
        assert_eq!(completed["status"], "completed");
        assert_eq!(completed["steps"][0]["content"][0]["uri"], "gs://test-bucket/videos/bird.mp4");
        create.assert_async().await;
        get.assert_async().await;
    }
}
