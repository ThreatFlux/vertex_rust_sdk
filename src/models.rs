//! Request and response models for Vertex AI API

use crate::types::{
    Candidate, CodeExecutionResult, Content, ExecutableCode, FinishReason, FunctionCall,
    FunctionCallingConfig, GenerationConfig, GroundingChunk, GroundingConfig, GroundingMetadata,
    GroundingSupport, ModalityTokenCount, Part, PromptFeedback, RequestMetadata, SafetySetting,
    Tool, ToolConfig, UsageMetadata,
};
use crate::unique_fields::{debug_without_values, private_json, settle_fields, unique_fields};
use crate::Timestamp;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::BTreeMap;

// Re-export models API types for convenience
pub use crate::api::models::{
    ListLocationsResponse, ListModelsResponse, Location, Model, ModelsApi, TemperatureRange,
    TopPRange,
};

private_json! {
GenerateContentRequestJson: Serialize as "GenerateContentRequest";

/// Request to generate content
///
/// Debug output shows only the names of [`Self::extra`], because its values can
/// hold a credential.
#[derive(Clone, Default, Deserialize)]
pub struct GenerateContentRequest {
    /// Input content
    pub contents: Vec<Content>,
    /// Generation configuration
    #[serde(rename = "generationConfig")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation_config: Option<GenerationConfig>,
    /// Safety settings
    #[serde(rename = "safetySettings")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub safety_settings: Option<Vec<SafetySetting>>,
    /// Tools for function calling
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<Tool>>,
    /// System instruction
    #[serde(rename = "systemInstruction")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_instruction: Option<Content>,
    /// Cached content reference
    #[serde(rename = "cachedContent")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_content: Option<String>,
    /// Tool configuration
    #[serde(rename = "toolConfig")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_config: Option<ToolConfig>,
    /// Labels for billing reports
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
    /// Model Armor templates that screen the prompt and the response
    ///
    /// Vertex refuses this together with `safety_settings`.
    #[serde(rename = "modelArmorConfig")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_armor_config: Option<ModelArmorConfig>,
    /// Where to store generated media
    #[serde(rename = "outputConfig")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_config: Option<MediaOutputConfig>,
    /// Any other request fields, by their names in the API. One that also has a
    /// field here replaces the value of that field.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
    /// Optional metadata retained locally (not serialized to Vertex API).
    #[serde(skip_serializing, skip_deserializing)]
    pub metadata: Option<RequestMetadata>,
}
}

unique_fields!(GenerateContentRequest, GenerateContentRequestJson, extra);
unique_fields!(CountTokensRequest, CountTokensRequestJson, extra);
debug_without_values!(
    GenerateContentRequest {
        contents,
        generation_config,
        tools,
        safety_settings,
        system_instruction,
        cached_content,
        tool_config,
        labels,
        model_armor_config,
        output_config,
        metadata,
    },
    extra
);
debug_without_values!(
    CountTokensRequest { contents, system_instruction, tools, generation_config },
    extra
);

impl GenerateContentRequest {
    /// Create a new request with a single text prompt
    #[must_use]
    pub fn new<S: Into<String>>(prompt: S) -> Self {
        Self {
            contents: vec![Content::user_text(prompt)],
            generation_config: Some(GenerationConfig::default()),
            ..Self::default()
        }
    }

    /// Create a new request with multiple contents (for conversations)
    #[must_use]
    pub fn with_contents(contents: Vec<Content>) -> Self {
        Self { contents, generation_config: Some(GenerationConfig::default()), ..Self::default() }
    }

    /// Add generation configuration
    #[must_use]
    pub fn with_generation_config(mut self, config: GenerationConfig) -> Self {
        self.generation_config = Some(config);
        self
    }

    /// Add safety settings
    #[must_use]
    pub fn with_safety_settings(mut self, settings: Vec<SafetySetting>) -> Self {
        self.safety_settings = Some(settings);
        self
    }

    /// Add tools for function calling
    #[must_use]
    pub fn with_tools(mut self, tools: Vec<Tool>) -> Self {
        self.tools = Some(tools);
        self
    }

    /// Add one tool to those already set
    #[must_use]
    pub fn with_tool(mut self, tool: Tool) -> Self {
        self.tools.get_or_insert_default().push(tool);
        self
    }

    /// Add system instruction
    #[must_use]
    pub fn with_system_instruction(mut self, instruction: Content) -> Self {
        self.system_instruction = Some(instruction);
        self
    }

    /// Add system instruction from text
    #[must_use]
    pub fn with_system_text<S: Into<String>>(mut self, text: S) -> Self {
        self.system_instruction = Some(Content::system_text(text));
        self
    }

    /// Set cached content reference
    #[must_use]
    pub fn with_cached_content<S: Into<String>>(mut self, cache_id: S) -> Self {
        self.cached_content = Some(cache_id.into());
        self
    }

    /// Set cached content from `CachedContentRef`
    #[must_use]
    pub fn with_cache_ref(mut self, cache_ref: &crate::cache::CachedContentRef) -> Self {
        self.cached_content = Some(cache_ref.name.clone());
        self
    }

    /// Enable Google Search grounding with default configuration
    #[must_use]
    pub fn with_google_search(self) -> Self {
        self.with_tool(Tool::google_search())
    }

    /// Enable Google Search grounding
    ///
    /// The service has no attribution option, so the configuration has no
    /// effect.
    #[must_use]
    #[deprecated(
        since = "2.0.0",
        note = "use `with_google_search`, or `with_tool` and `Tool::google_search_with`"
    )]
    pub fn with_grounding(self, _config: GroundingConfig) -> Self {
        self.with_google_search()
    }

    /// Enable Google Search grounding
    ///
    /// The service has no option to turn attribution off.
    #[must_use]
    #[deprecated(
        since = "2.0.0",
        note = "use `with_google_search`; the service has no attribution option"
    )]
    pub fn with_google_search_no_attribution(self) -> Self {
        self.with_google_search()
    }

    /// Set tool configuration
    #[must_use]
    pub fn with_tool_config(mut self, tool_config: ToolConfig) -> Self {
        self.tool_config = Some(tool_config);
        self
    }

    /// Set function calling mode to AUTO (default)
    #[must_use]
    pub fn with_function_calling_auto(mut self) -> Self {
        self.tool_config = Some(ToolConfig::auto());
        self
    }

    /// Set function calling mode to ANY (force function calling)
    #[must_use]
    pub fn with_function_calling_any(mut self) -> Self {
        self.tool_config = Some(ToolConfig::any());
        self
    }

    /// Set function calling mode to NONE (disable function calling)
    #[must_use]
    pub fn with_function_calling_none(mut self) -> Self {
        self.tool_config = Some(ToolConfig::none());
        self
    }

    /// Set function calling mode to VALIDATED
    #[must_use]
    pub fn with_function_calling_validated(mut self) -> Self {
        self.tool_config = Some(ToolConfig::validated());
        self
    }

    /// Force specific functions to be called
    #[must_use]
    pub fn with_force_functions(mut self, function_names: Vec<String>) -> Self {
        self.tool_config = Some(ToolConfig::with_config(
            FunctionCallingConfig::any_with_functions(function_names),
        ));
        self
    }

    /// Add a label for billing reports
    #[must_use]
    pub fn with_label<K: Into<String>, V: Into<String>>(mut self, key: K, value: V) -> Self {
        self.labels.insert(key.into(), value.into());
        self
    }

    /// Screen the prompt and the response with Model Armor
    #[must_use]
    pub fn with_model_armor(mut self, config: ModelArmorConfig) -> Self {
        self.model_armor_config = Some(config);
        self
    }

    /// Write generated media to a Cloud Storage prefix, such as `gs://bucket/dir/`
    #[must_use]
    pub fn with_output_uri_prefix<S: Into<String>>(mut self, prefix: S) -> Self {
        self.output_config = Some(MediaOutputConfig { output_uri_prefix: Some(prefix.into()) });
        self
    }

    /// Set a request field by its name in the API, such as one that has no field here
    ///
    /// When the request also has a typed field of that name, this value replaces
    /// the typed one, whichever was set first.
    #[must_use]
    pub fn with_extra<S: Into<String>>(mut self, name: S, value: serde_json::Value) -> Self {
        self.extra.insert(name.into(), value);
        self
    }

    /// The same request, with overrides of typed fields moved to these fields.
    pub(crate) fn effective(&self) -> Cow<'_, Self> {
        let config_extra = self.generation_config.as_ref().is_some_and(|c| !c.extra.is_empty());
        if self.extra.is_empty() && !config_extra {
            return Cow::Borrowed(self);
        }
        let mut request = self.clone();
        settle_fields!(request.extra, {
            "contents" => contents,
            "safetySettings" => safety_settings,
            "systemInstruction" => system_instruction,
            "cachedContent" => cached_content,
            "toolConfig" => tool_config,
            "labels" => labels,
            "modelArmorConfig" => model_armor_config,
            "outputConfig" => output_config,
        });
        // These two types can hold JSON that they do not know, so they always fit.
        // An override of another shape is sent as it is, and the typed value is not.
        if let Some(tools) = request.extra.remove("tools") {
            let tool = |json: &Value| {
                Tool::deserialize(json).unwrap_or_else(|_| Tool::Other(json.clone()))
            };
            request.tools = tools.as_array().map(|tools| tools.iter().map(tool).collect());
            if request.tools.is_none() {
                request.extra.insert("tools".to_string(), tools);
            }
        }
        match request.extra.remove("generationConfig") {
            Some(Value::Object(options)) => {
                let extra = options.into_iter().collect();
                request.generation_config =
                    Some(GenerationConfig { extra, ..GenerationConfig::model_defaults() });
            }
            Some(other) => {
                request.generation_config = None;
                request.extra.insert("generationConfig".to_string(), other);
            }
            None => {}
        }
        if let Some(config) = &mut request.generation_config {
            config.settle();
        }
        Cow::Owned(request)
    }

    /// Continue the conversation of a request that is [`Self::effective`].
    pub(crate) fn push_contents(&mut self, contents: impl IntoIterator<Item = Content>) {
        match self.extra.get_mut("contents") {
            Some(Value::Array(conversation)) => {
                conversation.extend(contents.into_iter().map(|content| serde_json::json!(content)));
            }
            _ => self.contents.extend(contents),
        }
    }

    /// Attach request metadata.
    #[must_use]
    pub fn with_metadata(mut self, metadata: RequestMetadata) -> Self {
        self.metadata = Some(metadata);
        self
    }
}

/// Model Armor templates for a request, by their full resource names
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelArmorConfig {
    /// Template that screens the prompt
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_template_name: Option<String>,
    /// Template that screens the response
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_template_name: Option<String>,
}

/// Where Vertex stores generated media
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaOutputConfig {
    /// Cloud Storage prefix, such as `gs://bucket/dir/`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_uri_prefix: Option<String>,
}

/// A Gemini 4 generation segment returned by the v1beta1 continuation API.
#[derive(Debug, Clone)]
pub struct GenerateContentSegment<T> {
    /// Normal generation response or streaming chunk for this segment.
    pub response: T,
    /// Opaque token for the next segment, when generation can continue.
    pub continuation_token: Option<String>,
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for GenerateContentSegment<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let continuation_token =
            value.pointer("/candidates/0/continuationToken").and_then(Value::as_str);
        let continuation_token = continuation_token.map(str::to_owned);
        let response = serde_json::from_value(value).map_err(serde::de::Error::custom)?;
        Ok(Self { response, continuation_token })
    }
}

/// Response from generate content
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(try_from = "GenerationResponseWire")]
pub struct GenerateContentResponse {
    /// Generated candidates
    pub candidates: Vec<Candidate>,
    /// Usage metadata
    #[serde(rename = "usageMetadata")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_metadata: Option<UsageMetadata>,
    /// Grounding metadata of the first candidate that has it
    ///
    /// The service returns it on the candidate, and reading a response copies
    /// it here.
    #[serde(rename = "groundingMetadata")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grounding_metadata: Option<GroundingMetadata>,
    /// Why Vertex refused the prompt, when it did
    #[serde(rename = "promptFeedback")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_feedback: Option<PromptFeedback>,
    /// Version of the model that answered
    #[serde(rename = "modelVersion")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_version: Option<String>,
    /// ID of the response
    #[serde(rename = "responseId")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_id: Option<String>,
    /// When Vertex received the request
    #[serde(rename = "createTime")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub create_time: Option<Timestamp>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GenerationResponseWire {
    candidates: Option<Vec<Candidate>>,
    usage_metadata: Option<UsageMetadata>,
    grounding_metadata: Option<GroundingMetadata>,
    prompt_feedback: Option<PromptFeedback>,
    model_version: Option<String>,
    response_id: Option<String>,
    create_time: Option<Timestamp>,
}

impl TryFrom<GenerationResponseWire> for GenerateContentResponse {
    type Error = &'static str;

    fn try_from(wire: GenerationResponseWire) -> Result<Self, Self::Error> {
        if wire.candidates.is_none()
            && wire.usage_metadata.is_none()
            && wire.grounding_metadata.is_none()
            && wire.prompt_feedback.is_none()
            && wire.response_id.is_none()
        {
            return Err("missing content generation response fields");
        }
        let candidates = wire.candidates.unwrap_or_default();
        // The sources have to belong to the answer that `text()` returns.
        let grounding_metadata =
            wire.grounding_metadata.or_else(|| candidates.first()?.grounding_metadata.clone());
        Ok(Self {
            candidates,
            usage_metadata: wire.usage_metadata,
            grounding_metadata,
            prompt_feedback: wire.prompt_feedback,
            model_version: wire.model_version,
            response_id: wire.response_id,
            create_time: wire.create_time,
        })
    }
}

impl GenerateContentResponse {
    /// Get the reason why Vertex refused the prompt, such as `SAFETY`
    ///
    /// A refused prompt has no candidates, so there is no finish reason.
    #[must_use]
    pub fn block_reason(&self) -> Option<&str> {
        self.prompt_feedback.as_ref()?.block_reason.as_deref()
    }

    /// Check if Vertex refused the prompt
    #[must_use]
    pub fn is_blocked(&self) -> bool {
        self.block_reason().is_some()
    }

    /// Get the text from the first candidate, if available
    ///
    /// Joins all of its text parts and leaves thinking out.
    #[must_use]
    pub fn text(&self) -> Option<String> {
        self.candidates.first().and_then(Candidate::text)
    }

    /// Parse the response text as JSON
    ///
    /// # Errors
    ///
    /// Returns an error when the response does not contain text or when the
    /// text cannot be parsed as JSON.
    pub fn json(&self) -> Result<serde_json::Value, Box<dyn std::error::Error + Send + Sync>> {
        self.text().map_or_else(
            || Err("No text response available".into()),
            |text| serde_json::from_str(&text).map_err(Into::into),
        )
    }

    /// Parse the response text as a specific type
    ///
    /// # Errors
    ///
    /// Returns an error when the response text is absent or cannot be parsed
    /// into the requested type.
    pub fn json_as<T>(&self) -> Result<T, Box<dyn std::error::Error + Send + Sync>>
    where
        T: serde::de::DeserializeOwned,
    {
        self.text().map_or_else(
            || Err("No text response available".into()),
            |text| serde_json::from_str(&text).map_err(Into::into),
        )
    }

    /// Check if the response appears to be valid JSON
    #[must_use]
    pub fn is_json(&self) -> bool {
        self.json().is_ok()
    }

    /// Get structured data as a pretty-printed JSON string
    #[must_use]
    pub fn json_pretty(&self) -> Option<String> {
        self.json().ok().and_then(|value| serde_json::to_string_pretty(&value).ok())
    }

    /// Get all function calls from the first candidate
    #[must_use]
    pub fn function_calls(&self) -> Vec<FunctionCall> {
        self.candidates
            .first()
            .map(|candidate| {
                candidate.content.parts.iter().filter_map(Part::as_function_call).cloned().collect()
            })
            .unwrap_or_default()
    }

    /// Get all executable code from the first candidate
    #[must_use]
    pub fn executable_code(&self) -> Vec<ExecutableCode> {
        self.candidates
            .first()
            .map(|candidate| {
                candidate
                    .content
                    .parts
                    .iter()
                    .filter_map(Part::as_executable_code)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Get all code execution results from the first candidate
    #[must_use]
    pub fn code_execution_results(&self) -> Vec<CodeExecutionResult> {
        self.candidates
            .first()
            .map(|candidate| {
                candidate
                    .content
                    .parts
                    .iter()
                    .filter_map(Part::as_code_execution_result)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Get the finish reason from the first candidate
    #[must_use]
    pub fn finish_reason(&self) -> Option<&FinishReason> {
        self.candidates.first()?.finish_reason.as_ref()
    }

    /// Get all thinking content from the first candidate
    #[must_use]
    pub fn thinking_content(&self) -> Vec<String> {
        self.candidates
            .first()
            .map(|candidate| {
                candidate
                    .content
                    .parts
                    .iter()
                    .filter_map(Part::as_thinking)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Get the first thinking content, if available
    #[must_use]
    pub fn thinking_text(&self) -> Option<String> {
        self.thinking_content().into_iter().next()
    }

    /// Check if the response contains thinking content
    #[must_use]
    pub fn has_thinking(&self) -> bool {
        self.candidates.first().is_some_and(|candidate| {
            candidate.content.parts.iter().any(|part| part.as_thinking().is_some())
        })
    }

    /// Get text content excluding thinking parts
    #[must_use]
    pub fn text_without_thinking(&self) -> Option<String> {
        self.text()
    }

    /// Get combined thinking and text content with clear separation
    #[must_use]
    pub fn full_response(&self) -> String {
        let mut response = String::new();

        if let Some(candidate) = self.candidates.first() {
            let thinking_parts: Vec<_> =
                candidate.content.parts.iter().filter_map(Part::as_thinking).collect();

            let text_parts: Vec<_> =
                candidate.content.parts.iter().filter_map(Part::as_text).collect();

            if !thinking_parts.is_empty() {
                response.push_str("--- THINKING ---\n");
                for thought in thinking_parts {
                    response.push_str(thought);
                    response.push('\n');
                }
                response.push_str("--- END THINKING ---\n\n");
            }

            if !text_parts.is_empty() {
                for text in text_parts {
                    response.push_str(text);
                }
            }
        }

        response
    }

    /// Get grounding metadata, if available
    #[must_use]
    pub const fn grounding_metadata(&self) -> Option<&GroundingMetadata> {
        self.grounding_metadata.as_ref()
    }

    /// Check if the response contains grounding information
    #[must_use]
    pub const fn has_grounding(&self) -> bool {
        self.grounding_metadata.is_some()
    }

    /// Get all web search queries used for grounding
    #[must_use]
    pub fn web_search_queries(&self) -> Vec<String> {
        self.grounding_metadata
            .as_ref()
            .and_then(|metadata| metadata.web_search_queries.as_ref())
            .cloned()
            .unwrap_or_default()
    }

    /// Get all grounding chunks (citations/sources)
    #[must_use]
    pub fn grounding_chunks(&self) -> Vec<&GroundingChunk> {
        self.grounding_metadata
            .as_ref()
            .and_then(|metadata| metadata.grounding_chunks.as_ref())
            .map(|chunks| chunks.iter().collect())
            .unwrap_or_default()
    }

    /// Get all grounding supports (confidence scores and text spans)
    #[must_use]
    pub fn grounding_supports(&self) -> Vec<&GroundingSupport> {
        self.grounding_metadata
            .as_ref()
            .and_then(|metadata| metadata.grounding_supports.as_ref())
            .map(|supports| supports.iter().collect())
            .unwrap_or_default()
    }
}

private_json! {
#[serde(rename_all = "camelCase")]
CountTokensRequestJson: Serialize as "CountTokensRequest";

/// Request to count tokens
///
/// Set the same system instruction, tools, and generation configuration as in
/// the request that you plan to send, because they count too. Use
/// [`VertexClient::count_request_tokens`](crate::VertexClient::count_request_tokens)
/// to count a [`GenerateContentRequest`].
///
/// Debug output shows only the names of [`Self::extra`], because its values can
/// hold a credential.
#[derive(Clone, Default, Deserialize)]
pub struct CountTokensRequest {
    /// Input content
    #[serde(default)]
    pub contents: Vec<Content>,
    /// System instruction
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_instruction: Option<Content>,
    /// Tools
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<Tool>>,
    /// Generation configuration, whose response schema counts
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation_config: Option<GenerationConfig>,
    /// Any other request fields, by their names in the API. One that also has a
    /// field here replaces the value of that field.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}
}

impl CountTokensRequest {
    /// Create a new request with a single text prompt
    #[must_use]
    pub fn new<S: Into<String>>(prompt: S) -> Self {
        Self::with_contents(vec![Content::user_text(prompt)])
    }

    /// Create a new request with multiple contents
    #[must_use]
    pub const fn with_contents(contents: Vec<Content>) -> Self {
        Self {
            contents,
            system_instruction: None,
            tools: None,
            generation_config: None,
            extra: BTreeMap::new(),
        }
    }
}

impl From<&GenerateContentRequest> for CountTokensRequest {
    fn from(request: &GenerateContentRequest) -> Self {
        let mut request = request.effective().into_owned();
        let counted = ["contents", "systemInstruction", "tools", "generationConfig"];
        request.extra.retain(|name, _| counted.contains(&name.as_str()));
        Self {
            contents: request.contents,
            system_instruction: request.system_instruction,
            tools: request.tools,
            generation_config: request.generation_config,
            extra: request.extra,
        }
    }
}

/// Response from count tokens
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CountTokensResponse {
    /// Total number of tokens
    #[serde(default)]
    pub total_tokens: i32,
    /// Number of billable characters, for models that are billed that way
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_billable_characters: Option<i32>,
    /// Tokens by modality
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prompt_tokens_details: Vec<ModalityTokenCount>,
}

/// Response from compute tokens
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputeTokensResponse {
    /// Tokens of each content in the request
    #[serde(default)]
    pub tokens_info: Vec<TokensInfo>,
}

/// Tokens of one content
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TokensInfo {
    /// Role of the content
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Token IDs
    #[serde(deserialize_with = "crate::int64::list")]
    pub token_ids: Vec<i64>,
    /// Bytes of each token, in base64
    pub tokens: Vec<String>,
}

/// Streaming response chunk
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(try_from = "GenerationResponseWire")]
pub struct StreamingResponse {
    /// Generated candidates
    pub candidates: Vec<Candidate>,
    /// Usage metadata (only in final chunk)
    #[serde(rename = "usageMetadata")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_metadata: Option<UsageMetadata>,
    /// Grounding metadata of the first candidate that has it
    ///
    /// The service returns it on the candidate, and reading a response copies
    /// it here.
    #[serde(rename = "groundingMetadata")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grounding_metadata: Option<GroundingMetadata>,
    /// Why Vertex refused the prompt, when it did
    #[serde(rename = "promptFeedback")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_feedback: Option<PromptFeedback>,
    /// Version of the model that answered
    #[serde(rename = "modelVersion")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_version: Option<String>,
    /// ID of the response
    #[serde(rename = "responseId")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_id: Option<String>,
    /// When Vertex received the request
    #[serde(rename = "createTime")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub create_time: Option<Timestamp>,
}

impl TryFrom<GenerationResponseWire> for StreamingResponse {
    type Error = &'static str;

    fn try_from(wire: GenerationResponseWire) -> Result<Self, Self::Error> {
        let response = GenerateContentResponse::try_from(wire)?;
        Ok(Self {
            candidates: response.candidates,
            usage_metadata: response.usage_metadata,
            grounding_metadata: response.grounding_metadata,
            prompt_feedback: response.prompt_feedback,
            model_version: response.model_version,
            response_id: response.response_id,
            create_time: response.create_time,
        })
    }
}

impl StreamingResponse {
    /// Get the reason why Vertex refused the prompt, such as `SAFETY`
    ///
    /// A refused prompt has no candidates, so there is no finish reason.
    #[must_use]
    pub fn block_reason(&self) -> Option<&str> {
        self.prompt_feedback.as_ref()?.block_reason.as_deref()
    }

    /// Check if Vertex refused the prompt
    #[must_use]
    pub fn is_blocked(&self) -> bool {
        self.block_reason().is_some()
    }

    /// Get the finish reason from the first candidate
    #[must_use]
    pub fn finish_reason(&self) -> Option<&FinishReason> {
        self.candidates.first()?.finish_reason.as_ref()
    }

    /// Get the text from the first candidate, if available
    ///
    /// Joins all of its text parts and leaves thinking out.
    #[must_use]
    pub fn text(&self) -> Option<String> {
        self.candidates.first().and_then(Candidate::text)
    }

    /// Get all executable code from the first candidate
    #[must_use]
    pub fn executable_code(&self) -> Vec<ExecutableCode> {
        self.candidates
            .first()
            .map(|candidate| {
                candidate
                    .content
                    .parts
                    .iter()
                    .filter_map(Part::as_executable_code)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Get all code execution results from the first candidate
    #[must_use]
    pub fn code_execution_results(&self) -> Vec<CodeExecutionResult> {
        self.candidates
            .first()
            .map(|candidate| {
                candidate
                    .content
                    .parts
                    .iter()
                    .filter_map(Part::as_code_execution_result)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Check if this is the final chunk (has usage metadata)
    #[must_use]
    pub const fn is_final(&self) -> bool {
        self.usage_metadata.is_some()
    }

    /// Get thinking content from the first candidate, if available
    #[must_use]
    pub fn thinking_content(&self) -> Vec<String> {
        self.candidates
            .first()
            .map(|candidate| {
                candidate
                    .content
                    .parts
                    .iter()
                    .filter_map(Part::as_thinking)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Get the first thinking content, if available
    #[must_use]
    pub fn thinking_text(&self) -> Option<String> {
        self.thinking_content().into_iter().next()
    }

    /// Check if this chunk contains thinking content
    #[must_use]
    pub fn has_thinking(&self) -> bool {
        self.candidates.first().is_some_and(|candidate| {
            candidate.content.parts.iter().any(|part| part.as_thinking().is_some())
        })
    }

    /// Get grounding metadata from this chunk, if available
    #[must_use]
    pub const fn grounding_metadata(&self) -> Option<&GroundingMetadata> {
        self.grounding_metadata.as_ref()
    }

    /// Check if this chunk contains grounding information
    #[must_use]
    pub const fn has_grounding(&self) -> bool {
        self.grounding_metadata.is_some()
    }

    /// Get web search queries from this chunk
    #[must_use]
    pub fn web_search_queries(&self) -> Vec<String> {
        self.grounding_metadata
            .as_ref()
            .and_then(|metadata| metadata.web_search_queries.as_ref())
            .cloned()
            .unwrap_or_default()
    }

    /// Get grounding chunks from this response chunk
    #[must_use]
    pub fn grounding_chunks(&self) -> Vec<&GroundingChunk> {
        self.grounding_metadata
            .as_ref()
            .and_then(|metadata| metadata.grounding_chunks.as_ref())
            .map(|chunks| chunks.iter().collect())
            .unwrap_or_default()
    }
}

/// Chat message for simplified chat interface
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    /// Create a user message
    #[must_use]
    pub fn user<S: Into<String>>(content: S) -> Self {
        Self { role: "user".to_string(), content: content.into() }
    }

    /// Create a model/assistant message
    #[must_use]
    pub fn assistant<S: Into<String>>(content: S) -> Self {
        Self { role: "model".to_string(), content: content.into() }
    }

    /// Create a system message
    #[must_use]
    pub fn system<S: Into<String>>(content: S) -> Self {
        Self { role: "system".to_string(), content: content.into() }
    }
}

impl From<ChatMessage> for Content {
    fn from(message: ChatMessage) -> Self {
        Self { role: message.role, parts: vec![Part::text(message.content)] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_content_request() {
        let request = GenerateContentRequest::new("Hello, world!");
        assert_eq!(request.contents.len(), 1);
        assert!(request.generation_config.is_some());

        if let Part::Text { text } = &request.contents[0].parts[0] {
            assert_eq!(text, "Hello, world!");
        } else {
            panic!("Expected text part");
        }
    }

    #[test]
    fn test_chat_message() {
        let user_msg = ChatMessage::user("Hello");
        assert_eq!(user_msg.role, "user");
        assert_eq!(user_msg.content, "Hello");

        let content: Content = user_msg.into();
        assert_eq!(content.role, "user");
        assert_eq!(content.parts.len(), 1);
    }

    #[test]
    fn test_count_tokens_request() {
        let request = CountTokensRequest::new("Count these tokens");
        assert_eq!(request.contents.len(), 1);
    }

    #[test]
    fn test_generate_content_request_with_grounding() {
        let request = GenerateContentRequest::new("What's the latest news?").with_google_search();

        assert!(request.tools.is_some());
        let tools = request.tools.unwrap();
        assert_eq!(tools.len(), 1);

        assert!(matches!(tools[0], Tool::GoogleSearch { .. }));
    }

    #[test]
    #[allow(deprecated)]
    fn retired_grounding_options_send_the_current_search_tool() {
        for request in [
            GenerateContentRequest::new("Current events")
                .with_grounding(GroundingConfig::without_attribution()),
            GenerateContentRequest::new("Current events").with_google_search_no_attribution(),
        ] {
            assert_eq!(
                serde_json::to_value(request.tools).unwrap(),
                serde_json::json!([{"googleSearch": {}}])
            );
        }
    }
}
