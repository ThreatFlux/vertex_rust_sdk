pub use super::citations::Citation;
use super::request_parts::SystemPrompt;
pub use super::tools::{
    RequestTool, Tool, WebSearchLocationType, WebSearchTool, WebSearchToolType,
    WebSearchUserLocation,
};
use crate::unique_fields::{private_json, unique_fields};
use crate::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

mod content;
mod stream_events;
mod usage;

pub use content::*;
pub use stream_events::*;
pub use usage::*;

/// Default Anthropics API version required by Vertex Claude endpoints.
pub const DEFAULT_VERTEX_ANTHROPIC_VERSION: &str = "vertex-2023-10-16";

/// Beta tag required to enable Anthropic Web Search tooling (original).
pub const CLAUDE_WEB_SEARCH_BETA_TAG: &str = "web-search-2025-03-05";
/// Beta tag for the 2026-02-09 web search variant (4.6 models with dynamic filtering).
pub const CLAUDE_WEB_SEARCH_V2_BETA_TAG: &str = "web-search-2026-02-09";
/// Beta tag required to unlock the 1M-token context window for Sonnet 4/4.5.
pub const CLAUDE_LONG_CONTEXT_BETA_TAG: &str = "context-1m-2025-08-07";

/// Anthropics message role for Claude requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// User supplied content.
    User,
    /// Assistant generated content.
    Assistant,
    /// System level instruction.
    System,
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::User => write!(f, "user"),
            Self::Assistant => write!(f, "assistant"),
            Self::System => write!(f, "system"),
        }
    }
}

/// Preferred tool selection behaviour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(untagged)]
pub enum ToolChoice {
    /// Let Claude decide when to invoke tools.
    #[default]
    Auto,
    /// Force a specific tool invocation.
    Tool { name: String },
    /// Permit any tool use.
    Any,
    /// Disable tool use entirely.
    None,
}

private_json! {
MetadataJson: Serialize as "Metadata";

/// Arbitrary metadata associated with a request.
#[allow(clippy::derive_partial_eq_without_eq)]
#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct Metadata {
    /// Optional user identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    /// Additional key/value pairs forwarded to Anthropic.
    #[serde(flatten)]
    pub custom: HashMap<String, serde_json::Value>,
}
}

unique_fields!(Metadata, MetadataJson, custom);

impl Metadata {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with_user_id(mut self, user_id: impl Into<String>) -> Self {
        self.user_id = Some(user_id.into());
        self
    }

    #[must_use]
    pub fn with_custom(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        self.custom.insert(key.into(), value);
        self
    }
}

/// Reason why generation stopped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum StopReason {
    MaxTokens,
    EndTurn,
    StopSequence,
    ToolUse,
    PauseTurn,
    Refusal,
    ModelContextWindowExceeded,
    /// Claude could not satisfy the output schema.
    SchemaEnforcementFailed,
    /// A reason that this version does not know.
    #[serde(untagged)]
    Other(String),
}

/// Effort level for adaptive thinking mode (Claude 4.6+).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingEffort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

/// Thinking configuration (Claude 4.x+).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThinkingConfig {
    #[serde(rename = "type")]
    pub thinking_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_tool_use: Option<bool>,
    /// Effort level for adaptive and between-tools thinking. The client sends
    /// it as `output_config.effort` in the Claude Messages request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<ThinkingEffort>,
    /// Display control for thinking content in streaming responses.
    /// Set to `"omitted"` to suppress thinking text while preserving signature.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
}

impl ThinkingConfig {
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn enabled(budget_tokens: u32) -> Self {
        Self {
            thinking_type: "enabled".to_string(),
            budget_tokens: Some(budget_tokens),
            allow_tool_use: None,
            effort: None,
            display: None,
        }
    }

    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn enabled_with_tools(budget_tokens: u32) -> Self {
        Self {
            thinking_type: "enabled".to_string(),
            budget_tokens: Some(budget_tokens),
            allow_tool_use: Some(true),
            effort: None,
            display: None,
        }
    }

    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn disabled() -> Self {
        Self {
            thinking_type: "disabled".to_string(),
            budget_tokens: None,
            allow_tool_use: None,
            effort: None,
            display: None,
        }
    }

    /// Adaptive thinking — the model decides how much to think based on effort level.
    /// Recommended for Claude 4.6+ models. Replaces `budget_tokens`.
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn adaptive(effort: ThinkingEffort) -> Self {
        Self {
            thinking_type: "adaptive".to_string(),
            budget_tokens: None,
            allow_tool_use: None,
            effort: Some(effort),
            display: None,
        }
    }

    /// Skip up-front thinking and allow thinking between tool calls on Claude
    /// Sonnet 5.5. Supported effort levels are low, medium, and high.
    #[must_use]
    pub fn between_tools(effort: ThinkingEffort) -> Self {
        Self { thinking_type: "between_tools".to_string(), ..Self::adaptive(effort) }
    }

    /// Adaptive thinking with tool use enabled.
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn adaptive_with_tools(effort: ThinkingEffort) -> Self {
        Self {
            thinking_type: "adaptive".to_string(),
            budget_tokens: None,
            allow_tool_use: Some(true),
            effort: Some(effort),
            display: None,
        }
    }

    /// Omit thinking content from streaming responses (faster streaming).
    /// The signature is still preserved for multi-turn continuity.
    #[must_use]
    pub fn with_display_omitted(mut self) -> Self {
        self.display = Some("omitted".to_string());
        self
    }
}

/// Prompt caching control wrapper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheControl {
    #[serde(rename = "type")]
    pub cache_type: String,
    /// How long the cache is kept after its last use: `5m`, which is the
    /// default, or `1h`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl: Option<String>,
}

impl Default for CacheControl {
    fn default() -> Self {
        Self::ephemeral()
    }
}

impl CacheControl {
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn ephemeral() -> Self {
        Self { cache_type: "ephemeral".to_string(), ttl: None }
    }

    /// Keep the cache for an hour. Writing it costs more than the default.
    #[must_use]
    pub fn ephemeral_1h() -> Self {
        Self { ttl: Some("1h".to_string()), ..Self::ephemeral() }
    }
}

/// Primary Claude message definition used in request payloads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: Vec<ContentBlock>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Metadata>,
}

impl Message {
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn new(role: Role, content: Vec<ContentBlock>) -> Self {
        Self { role, content, metadata: None }
    }

    #[must_use]
    pub fn user(text: impl Into<String>) -> Self {
        Self::new(Role::User, vec![ContentBlock::text(text)])
    }

    #[must_use]
    pub fn assistant(text: impl Into<String>) -> Self {
        Self::new(Role::Assistant, vec![ContentBlock::text(text)])
    }

    #[must_use]
    pub fn system(text: impl Into<String>) -> Self {
        Self::new(Role::System, vec![ContentBlock::text(text)])
    }

    #[must_use]
    pub fn with_metadata(mut self, metadata: Metadata) -> Self {
        self.metadata = Some(metadata);
        self
    }
}

/// Convenience trait for pushing into optional vectors.
pub trait VecPush<T> {
    fn push_item(&mut self, item: T);
}

impl<T> VecPush<T> for Option<Vec<T>> {
    fn push_item(&mut self, item: T) {
        self.get_or_insert_with(Vec::new).push(item);
    }
}

/// JSON schema definition for structured output.
#[allow(clippy::derive_partial_eq_without_eq)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonSchemaOutput {
    /// Schema name used for identification.
    pub name: String,
    /// Optional description of the expected output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The JSON Schema object defining the output structure.
    pub schema: serde_json::Value,
}

/// Output format specification for structured responses.
#[allow(clippy::derive_partial_eq_without_eq)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OutputFormat {
    /// Constrain output to conform to a JSON schema.
    JsonSchema(JsonSchemaOutput),
}

/// Output configuration for structured responses (Claude 4.5+).
#[allow(clippy::derive_partial_eq_without_eq)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputConfig {
    /// The desired output format.
    pub format: OutputFormat,
}

impl OutputConfig {
    /// Create an output config requiring JSON conforming to the given schema.
    #[must_use]
    pub fn json_schema(name: impl Into<String>, schema: serde_json::Value) -> Self {
        Self {
            format: OutputFormat::JsonSchema(JsonSchemaOutput {
                name: name.into(),
                description: None,
                schema,
            }),
        }
    }

    /// Create an output config with a described JSON schema.
    #[must_use]
    pub fn json_schema_with_description(
        name: impl Into<String>,
        description: impl Into<String>,
        schema: serde_json::Value,
    ) -> Self {
        Self {
            format: OutputFormat::JsonSchema(JsonSchemaOutput {
                name: name.into(),
                description: Some(description.into()),
                schema,
            }),
        }
    }
}

/// Configuration for enabling citations in responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitationsConfig {
    pub enabled: bool,
}

impl CitationsConfig {
    #[must_use]
    pub const fn enabled() -> Self {
        Self { enabled: true }
    }
}

private_json! {
MessageRequestJson: Serialize as "MessageRequest";

/// Request payload for Claude via the Vertex Anthropic endpoint.
///
/// Debug output shows only the names of [`Self::extra_params`], because its
/// values can hold a credential.
#[derive(Clone, PartialEq, Deserialize)]
pub struct MessageRequest {
    #[serde(rename = "anthropic_version")]
    pub anthropic_version: String,
    pub max_tokens: u32,
    pub messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<SystemPrompt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(rename = "top_p", skip_serializing_if = "Option::is_none")]
    pub top_p: Option<f32>,
    #[serde(rename = "top_k", skip_serializing_if = "Option::is_none")]
    pub top_k: Option<u32>,
    #[serde(rename = "stop_sequences", skip_serializing_if = "Option::is_none")]
    pub stop_sequences: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<RequestTool>>,
    #[serde(rename = "tool_choice", skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Metadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_control: Option<CacheControl>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beta: Option<Vec<String>>,
    /// Structured output configuration (Claude 4.5+).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_config: Option<OutputConfig>,
    /// Enable citation generation for document content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub citations: Option<CitationsConfig>,
    #[serde(flatten)]
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub extra_params: HashMap<String, serde_json::Value>,
}
}

unique_fields!(MessageRequest, MessageRequestJson, extra_params);

#[allow(clippy::missing_const_for_fn)]
impl MessageRequest {
    /// Create a new Vertex Claude request with defaults.
    #[must_use]
    pub fn new() -> Self {
        Self {
            anthropic_version: DEFAULT_VERTEX_ANTHROPIC_VERSION.to_string(),
            max_tokens: 256,
            messages: Vec::new(),
            system: None,
            temperature: None,
            top_p: None,
            top_k: None,
            stop_sequences: None,
            stream: None,
            tools: None,
            tool_choice: None,
            thinking: None,
            metadata: None,
            cache_control: None,
            beta: None,
            output_config: None,
            citations: None,
            extra_params: HashMap::new(),
        }
    }

    #[must_use]
    pub fn max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = max_tokens;
        self
    }

    /// Set the system prompt as text. Replaces [`Self::system_blocks`].
    #[must_use]
    pub fn system(mut self, system: impl Into<String>) -> Self {
        self.system = Some(SystemPrompt::Text(system.into()));
        self
    }

    #[must_use]
    pub fn temperature(mut self, temperature: f32) -> Self {
        self.temperature = Some(temperature.clamp(0.0, 1.0));
        self
    }

    #[must_use]
    pub fn top_p(mut self, top_p: f32) -> Self {
        self.top_p = Some(top_p.clamp(0.0, 1.0));
        self
    }

    #[must_use]
    pub fn top_k(mut self, top_k: u32) -> Self {
        self.top_k = Some(top_k);
        self
    }

    #[must_use]
    pub fn add_stop_sequence(mut self, stop: impl Into<String>) -> Self {
        self.stop_sequences.push_item(stop.into());
        self
    }

    #[must_use]
    pub fn stream(mut self, stream: bool) -> Self {
        self.stream = Some(stream);
        self
    }

    #[must_use]
    pub fn add_message(mut self, message: Message) -> Self {
        self.messages.push(message);
        self
    }

    #[must_use]
    pub fn add_user_message(mut self, text: impl Into<String>) -> Self {
        self.messages.push(Message::user(text));
        self
    }

    #[must_use]
    pub fn add_assistant_message(mut self, text: impl Into<String>) -> Self {
        self.messages.push(Message::assistant(text));
        self
    }

    #[must_use]
    pub fn add_tool(mut self, tool: Tool) -> Self {
        self.tools.push_item(RequestTool::from(tool));
        self
    }

    /// Add a managed tool entry to the request.
    #[must_use]
    pub fn add_request_tool(mut self, tool: RequestTool) -> Self {
        self.tools.push_item(tool);
        self
    }

    /// Enable web search support for this request.
    #[must_use]
    pub fn add_web_search_tool(self, tool: WebSearchTool) -> Self {
        self.add_request_tool(RequestTool::from(tool))
    }

    #[must_use]
    pub fn tool_choice(mut self, choice: ToolChoice) -> Self {
        self.tool_choice = Some(choice);
        self
    }

    #[must_use]
    pub fn metadata(mut self, metadata: Metadata) -> Self {
        self.metadata = Some(metadata);
        self
    }

    #[must_use]
    pub fn thinking(mut self, config: ThinkingConfig) -> Self {
        self.thinking = Some(config);
        self
    }

    #[must_use]
    pub fn cache_control(mut self, cache_control: CacheControl) -> Self {
        self.cache_control = Some(cache_control);
        self
    }

    #[must_use]
    pub fn enable_beta_features(mut self, features: Vec<String>) -> Self {
        if features.is_empty() {
            self.beta = None;
        } else {
            self.beta = Some(features);
        }
        self
    }

    /// Set structured output configuration with JSON schema.
    #[must_use]
    pub fn output_config(mut self, config: OutputConfig) -> Self {
        self.output_config = Some(config);
        self
    }

    /// Enable citations for every document that has no setting of its own.
    ///
    /// See [`ContentBlock::with_citations`] to choose for a single document.
    #[must_use]
    pub fn enable_citations(mut self) -> Self {
        self.citations = Some(CitationsConfig::enabled());
        self
    }

    /// Set a parameter by its name in the API (e.g., memory tool configuration).
    ///
    /// When there also is a typed field of that name, this value replaces the
    /// typed one, whichever was set first.
    #[must_use]
    pub fn with_param(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        self.extra_params.insert(key.into(), value);
        self
    }
}

impl Default for MessageRequest {
    fn default() -> Self {
        Self::new()
    }
}

/// Minimal response representation used when parsing streaming deltas or final responses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MessageResponse {
    pub id: String,
    #[serde(rename = "type")]
    pub object_type: String,
    pub role: Role,
    pub content: Vec<ContentBlock>,
    pub stop_reason: Option<StopReason>,
    pub stop_sequence: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<Timestamp>,
}

impl MessageResponse {
    #[must_use]
    pub fn text(&self) -> String {
        self.content.iter().filter_map(|part| part.as_text()).collect::<Vec<_>>().join(" ")
    }
}

#[cfg(test)]
mod tests;
