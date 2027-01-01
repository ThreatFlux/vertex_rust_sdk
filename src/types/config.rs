use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

use crate::unique_fields::{debug_without_values, private_json, settle_fields, unique_fields};

/// Thinking levels supported by Gemini models with thinking mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[non_exhaustive]
pub enum ThinkingLevel {
    /// Minimize reasoning latency and token usage.
    Minimal,
    Low,
    /// Balance reasoning depth with latency.
    Medium,
    High,
    /// The deepest reasoning, for Gemini 4 Hydrogen and Neon and Gemini Helium.
    #[serde(rename = "XHIGH")]
    XHigh,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThinkingBudgetConfig {
    /// Thinking budget in tokens (0-32_768), -1 for auto, 0 to disable.
    #[serde(rename = "thinkingBudget")]
    pub thinking_budget: i32,
    #[serde(rename = "includeThoughts", skip_serializing_if = "Option::is_none")]
    include_thoughts: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThinkingLevelConfig {
    #[serde(rename = "thinkingLevel")]
    pub thinking_level: ThinkingLevel,
    #[serde(rename = "includeThoughts", skip_serializing_if = "Option::is_none")]
    include_thoughts: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThinkingSummaryConfig {
    #[serde(rename = "includeThoughts")]
    include_thoughts: bool,
}

/// Thinking configuration for models that support thinking mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ThinkingConfig {
    Budget(ThinkingBudgetConfig),
    Level(ThinkingLevelConfig),
    /// Use the model's default thinking level or budget.
    ModelDefault(ThinkingSummaryConfig),
}

impl ThinkingConfig {
    /// Create new thinking config with specific budget.
    #[must_use]
    pub fn with_budget(budget: i32) -> Self {
        Self::Budget(ThinkingBudgetConfig {
            thinking_budget: budget.clamp(0, 32_768),
            include_thoughts: None,
        })
    }

    /// Enable thinking with automatic budget control (-1).
    #[must_use]
    pub const fn auto() -> Self {
        Self::Budget(ThinkingBudgetConfig { thinking_budget: -1, include_thoughts: None })
    }

    /// Disable thinking mode via budget 0.
    #[must_use]
    pub const fn disabled() -> Self {
        Self::Budget(ThinkingBudgetConfig { thinking_budget: 0, include_thoughts: None })
    }

    /// Default thinking config with a moderate 1024 token budget.
    #[must_use]
    pub fn default_budget() -> Self {
        Self::with_budget(1024)
    }

    /// Enable thinking with a specified level.
    #[must_use]
    pub const fn with_level(level: ThinkingLevel) -> Self {
        Self::Level(ThinkingLevelConfig { thinking_level: level, include_thoughts: None })
    }

    /// Request thought summaries with the model's default reasoning configuration.
    #[must_use]
    pub const fn summaries() -> Self {
        Self::ModelDefault(ThinkingSummaryConfig { include_thoughts: true })
    }

    /// Control whether available thought summaries are returned.
    #[must_use]
    pub const fn with_summaries(mut self, include: bool) -> Self {
        match &mut self {
            Self::Budget(config) => config.include_thoughts = Some(include),
            Self::Level(config) => config.include_thoughts = Some(include),
            Self::ModelDefault(config) => config.include_thoughts = include,
        }
        self
    }

    /// Convenience for enabling low-level thinking.
    #[must_use]
    pub const fn low() -> Self {
        Self::with_level(ThinkingLevel::Low)
    }

    /// Convenience for enabling high-level thinking.
    #[must_use]
    pub const fn high() -> Self {
        Self::with_level(ThinkingLevel::High)
    }

    /// Convenience for enabling the deepest thinking.
    #[must_use]
    pub const fn xhigh() -> Self {
        Self::with_level(ThinkingLevel::XHigh)
    }

    /// Returns the configured thinking budget, if any.
    #[must_use]
    pub const fn budget_value(&self) -> Option<i32> {
        match self {
            Self::Budget(cfg) => Some(cfg.thinking_budget),
            Self::Level(_) | Self::ModelDefault(_) => None,
        }
    }

    /// Returns the configured thinking level, if any.
    #[must_use]
    pub const fn level_value(&self) -> Option<ThinkingLevel> {
        match self {
            Self::Level(cfg) => Some(cfg.thinking_level),
            Self::Budget(_) | Self::ModelDefault(_) => None,
        }
    }
}

/// Output modalities supported by Gemini content generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[non_exhaustive]
pub enum ResponseModality {
    /// Text output.
    Text,
    /// Generated images.
    Image,
    /// Generated speech audio.
    Audio,
    /// Generated video.
    Video,
}

/// Format and delivery of one kind of output.
///
/// This replaces `response_mime_type`, `response_schema`, `response_json_schema`
/// and `image_config`, which Vertex has deprecated.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseFormat {
    /// Format of text output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<TextResponseFormat>,
    /// Format of image output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageResponseFormat>,
    /// Format of audio output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioResponseFormat>,
    /// Format of video output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoResponseFormat>,
}

impl ResponseFormat {
    /// Return JSON that conforms to a JSON schema.
    #[must_use]
    pub fn json_schema(schema: Value) -> Self {
        let mime_type = Some("APPLICATION_JSON".to_string());
        Self {
            text: Some(TextResponseFormat { mime_type, schema: Some(schema) }),
            ..Self::default()
        }
    }
}

/// Format of text output.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextResponseFormat {
    /// `APPLICATION_JSON` or `TEXT_PLAIN`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// JSON schema for `APPLICATION_JSON` output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema: Option<Value>,
}

/// Format and delivery of image output.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageResponseFormat {
    /// `IMAGE_JPEG` or `IMAGE_PNG`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// Aspect ratio, such as `ASPECT_RATIO_SIXTEEN_BY_NINE`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    /// Size, such as `IMAGE_SIZE_TWO_K`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_size: Option<String>,
    /// `INLINE` or `URI`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<String>,
}

/// Format and delivery of audio output.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioResponseFormat {
    /// Encoding, such as `AUDIO_MP3`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// Sample rate in hertz.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<i32>,
    /// Bit rate of compressed audio, in bits per second.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_rate: Option<i32>,
    /// `INLINE` or `URI`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<String>,
}

/// Format and delivery of video output.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoResponseFormat {
    /// `ASPECT_RATIO_SIXTEEN_BY_NINE` or `ASPECT_RATIO_NINE_BY_SIXTEEN`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    /// Resolution, such as `1080p`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    /// Length, such as `8s`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<String>,
    /// `INLINE` or `URI`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<String>,
    /// Cloud Storage location for `URI` delivery.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gcs_uri: Option<String>,
}

/// How closely the model looks at images, video, and documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum MediaResolution {
    /// Fewest tokens.
    #[serde(rename = "MEDIA_RESOLUTION_LOW")]
    Low,
    #[serde(rename = "MEDIA_RESOLUTION_MEDIUM")]
    Medium,
    #[serde(rename = "MEDIA_RESOLUTION_HIGH")]
    High,
    /// Most detail. Only for a single part.
    #[serde(rename = "MEDIA_RESOLUTION_ULTRA_HIGH")]
    UltraHigh,
}

/// Which model answers a request that is sent to a routing endpoint.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingConfig {
    /// Let Vertex choose the model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_mode: Option<AutoRoutingMode>,
    /// Name the model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manual_mode: Option<ManualRoutingMode>,
}

/// What Vertex aims for when it chooses the model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoRoutingMode {
    /// `PRIORITIZE_QUALITY`, `BALANCED`, or `PRIORITIZE_COST`.
    pub model_routing_preference: String,
}

/// The model to route a request to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualRoutingMode {
    /// Name of a public model.
    pub model_name: String,
}

private_json! {
GenerationConfigJson: Serialize as "GenerationConfig";

/// Generation configuration for content generation.
///
/// Debug output shows only the names of [`Self::extra`].
#[derive(Clone, Deserialize)]
pub struct GenerationConfig {
    /// Temperature for randomness (0.0 to 1.0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,

    /// Top-p for nucleus sampling.
    #[serde(rename = "topP")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_p: Option<f32>,

    /// Top-k for top-k sampling.
    #[serde(rename = "topK")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_k: Option<i32>,

    /// Maximum number of output tokens.
    #[serde(rename = "maxOutputTokens")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<i32>,

    /// List of stop sequences.
    #[serde(rename = "stopSequences")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_sequences: Option<Vec<String>>,

    /// Candidate count.
    #[serde(rename = "candidateCount")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate_count: Option<i32>,

    /// Response MIME type for structured output (e.g., "application/json").
    #[serde(rename = "responseMimeType")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_mime_type: Option<String>,

    /// Response schema for structured output.
    #[serde(rename = "responseSchema")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_schema: Option<serde_json::Value>,

    /// Thinking configuration for models that support thinking mode.
    #[serde(rename = "thinkingConfig")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking_config: Option<ThinkingConfig>,

    /// Modalities to return, such as text and images or speech audio.
    #[serde(rename = "responseModalities", skip_serializing_if = "Option::is_none")]
    pub response_modalities: Option<Vec<ResponseModality>>,

    /// Vertex image generation options, such as `aspectRatio` and `imageSize`.
    #[serde(rename = "imageConfig", skip_serializing_if = "Option::is_none")]
    pub image_config: Option<serde_json::Value>,

    /// Vertex speech synthesis options, such as `voiceConfig`.
    #[serde(rename = "speechConfig", skip_serializing_if = "Option::is_none")]
    pub speech_config: Option<serde_json::Value>,

    /// Vertex audio transcription options, such as `languageCodes` and `wordTimestamp`.
    #[serde(rename = "audioTranscriptionConfig", skip_serializing_if = "Option::is_none")]
    pub audio_transcription_config: Option<serde_json::Value>,

    /// Format and delivery of each kind of output.
    #[serde(rename = "responseFormat", skip_serializing_if = "Option::is_none")]
    pub response_format: Option<Vec<ResponseFormat>>,

    /// Schema for structured output in JSON Schema. Vertex prefers
    /// `response_format`.
    #[serde(rename = "responseJsonSchema", skip_serializing_if = "Option::is_none")]
    pub response_json_schema: Option<Value>,

    /// How closely the model looks at the media in the request.
    #[serde(rename = "mediaResolution", skip_serializing_if = "Option::is_none")]
    pub media_resolution: Option<MediaResolution>,

    /// Seed for mostly repeatable output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<i32>,

    /// Penalty for words that already appeared, from -2.0 to 2.0.
    #[serde(rename = "presencePenalty", skip_serializing_if = "Option::is_none")]
    pub presence_penalty: Option<f32>,

    /// Penalty for words by how often they appeared, from -2.0 to 2.0.
    #[serde(rename = "frequencyPenalty", skip_serializing_if = "Option::is_none")]
    pub frequency_penalty: Option<f32>,

    /// Whether to return the log probabilities of the chosen tokens.
    #[serde(rename = "responseLogprobs", skip_serializing_if = "Option::is_none")]
    pub response_logprobs: Option<bool>,

    /// Number of other likely tokens to return for each chosen one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logprobs: Option<i32>,

    /// Which model answers a routed request.
    #[serde(rename = "routingConfig", skip_serializing_if = "Option::is_none")]
    pub routing_config: Option<RoutingConfig>,

    /// Whether the model understands timestamps in audio-only files.
    #[serde(rename = "audioTimestamp", skip_serializing_if = "Option::is_none")]
    pub audio_timestamp: Option<bool>,

    /// Any other generation options, by their names in the API. One that also
    /// has a field here replaces the value of that field.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}
}

unique_fields!(GenerationConfig, GenerationConfigJson, extra);
debug_without_values!(
    GenerationConfig {
        temperature,
        top_p,
        top_k,
        max_output_tokens,
        stop_sequences,
        candidate_count,
        response_mime_type,
        response_schema,
        thinking_config,
        response_modalities,
        image_config,
        speech_config,
        audio_transcription_config,
        response_format,
        response_json_schema,
        media_resolution,
        seed,
        presence_penalty,
        frequency_penalty,
        response_logprobs,
        logprobs,
        routing_config,
        audio_timestamp
    },
    extra
);

impl Default for GenerationConfig {
    fn default() -> Self {
        Self {
            temperature: Some(0.7),
            top_p: Some(1.0),
            top_k: Some(32),
            max_output_tokens: Some(2048),
            candidate_count: Some(1),
            ..Self::model_defaults()
        }
    }
}

impl GenerationConfig {
    /// Use the model's defaults for any generation options not explicitly set.
    #[must_use]
    pub const fn model_defaults() -> Self {
        Self {
            temperature: None,
            top_p: None,
            top_k: None,
            max_output_tokens: None,
            stop_sequences: None,
            candidate_count: None,
            response_mime_type: None,
            response_schema: None,
            thinking_config: None,
            response_modalities: None,
            image_config: None,
            speech_config: None,
            audio_transcription_config: None,
            response_format: None,
            response_json_schema: None,
            media_resolution: None,
            seed: None,
            presence_penalty: None,
            frequency_penalty: None,
            response_logprobs: None,
            logprobs: None,
            routing_config: None,
            audio_timestamp: None,
            extra: BTreeMap::new(),
        }
    }

    /// Add the format and delivery of one kind of output.
    #[must_use]
    pub fn with_response_format(mut self, format: ResponseFormat) -> Self {
        self.response_format.get_or_insert_default().push(format);
        self
    }

    /// Set how closely the model looks at the media in the request.
    #[must_use]
    pub const fn with_media_resolution(mut self, resolution: MediaResolution) -> Self {
        self.media_resolution = Some(resolution);
        self
    }

    /// Set a generation option by its name in the API, such as one that has no
    /// field here.
    ///
    /// When there also is a typed field of that name, this value replaces the
    /// typed one, whichever was set first.
    #[must_use]
    pub fn with_extra(mut self, name: impl Into<String>, value: Value) -> Self {
        self.extra.insert(name.into(), value);
        self
    }

    /// Move overrides of the options that depend on the model to their fields.
    pub(crate) fn settle(&mut self) {
        settle_fields!(self.extra, {
            "temperature" => temperature,
            "topP" => top_p,
            "topK" => top_k,
            "candidateCount" => candidate_count,
        });
    }

    /// Enable JSON structured output.
    #[must_use]
    pub fn with_json_response(mut self) -> Self {
        self.response_mime_type = Some("application/json".to_string());
        self
    }

    /// Set custom response MIME type.
    #[must_use]
    pub fn with_response_mime_type<S: Into<String>>(mut self, mime_type: S) -> Self {
        self.response_mime_type = Some(mime_type.into());
        self
    }

    /// Set response schema for structured output.
    #[must_use]
    pub fn with_response_schema(mut self, schema: serde_json::Value) -> Self {
        self.response_schema = Some(schema);
        self
    }

    /// Set JSON response with schema.
    #[must_use]
    pub fn with_json_schema(mut self, schema: serde_json::Value) -> Self {
        self.response_mime_type = Some("application/json".to_string());
        self.response_schema = Some(schema);
        self
    }

    /// Create a simple object schema with properties.
    #[must_use]
    #[allow(clippy::needless_pass_by_value)]
    pub fn create_object_schema(properties: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": properties
        })
    }

    /// Create a person extraction schema (example).
    #[must_use]
    pub fn person_schema() -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "Person's full name"},
                "age": {"type": "integer", "description": "Person's age in years"},
                "email": {"type": "string", "description": "Person's email address"}
            },
            "required": ["name"]
        })
    }

    /// Create a list schema for arrays.
    #[must_use]
    #[allow(clippy::needless_pass_by_value)]
    pub fn create_array_schema(item_schema: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "type": "array",
            "items": item_schema
        })
    }

    /// Create a recipe ingredients schema (example).
    #[must_use]
    pub fn recipe_ingredients_schema() -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "recipe_name": {"type": "string"},
                "ingredients": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string"},
                            "amount": {"type": "string"},
                            "unit": {"type": "string"}
                        },
                        "required": ["name", "amount"]
                    }
                }
            },
            "required": ["recipe_name", "ingredients"]
        })
    }

    /// Create an org chart schema (example).
    #[must_use]
    pub fn org_chart_schema() -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "company_name": {"type": "string"},
                "departments": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string"},
                            "position": {"type": "string"},
                            "level": {"type": "string"}
                        },
                        "required": ["name", "position"]
                    }
                }
            },
            "required": ["company_name", "departments"]
        })
    }

    /// Enable thinking mode with automatic budget.
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn with_thinking(mut self) -> Self {
        self.thinking_config = Some(ThinkingConfig::auto());
        self
    }

    /// Enable thinking mode with a level supported by the selected model.
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn with_thinking_level(mut self, level: ThinkingLevel) -> Self {
        self.thinking_config = Some(ThinkingConfig::with_level(level));
        self
    }

    /// Enable thinking mode with specific budget.
    #[must_use]
    pub fn with_thinking_budget(mut self, budget: i32) -> Self {
        self.thinking_config = Some(ThinkingConfig::with_budget(budget));
        self
    }

    /// Set custom thinking configuration.
    #[must_use]
    pub const fn with_thinking_config(mut self, config: ThinkingConfig) -> Self {
        self.thinking_config = Some(config);
        self
    }

    /// Disable thinking mode explicitly.
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn without_thinking(mut self) -> Self {
        self.thinking_config = Some(ThinkingConfig::disabled());
        self
    }
}
