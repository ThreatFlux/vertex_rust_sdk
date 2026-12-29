use serde::{Deserialize, Serialize};

use super::content::{Content, Part};
use super::grounding::GroundingMetadata;

/// Safety rating returned with model output.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafetyRating {
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub probability: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<bool>,
    /// How likely harm is, from 0 to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probability_score: Option<f32>,
    /// How severe harm would be, such as `HARM_SEVERITY_LOW`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    /// How severe harm would be, from 0 to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity_score: Option<f32>,
}

/// Why Vertex refused to answer a prompt.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptFeedback {
    /// Reason, such as `SAFETY`, `PROHIBITED_CONTENT`, or `MODEL_ARMOR`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_reason: Option<String>,
    /// Readable explanation of the reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_reason_message: Option<String>,
    /// Safety ratings of the prompt.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub safety_ratings: Vec<SafetyRating>,
}

/// Sources that the model quoted.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CitationMetadata {
    /// The quoted sources.
    #[serde(default)]
    pub citations: Vec<SourceCitation>,
}

/// A source that the model quoted, and where.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceCitation {
    /// First byte of the quote in the output.
    #[serde(default)]
    pub start_index: i32,
    /// Byte after the end of the quote in the output.
    #[serde(default)]
    pub end_index: i32,
    /// Address of the source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// Title of the source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// License of the source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Publication date, with `year`, `month`, and `day`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publication_date: Option<serde_json::Value>,
}

/// Pages that the URL context tool read.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UrlContextMetadata {
    /// One entry for each page.
    #[serde(default)]
    pub url_metadata: Vec<UrlMetadata>,
}

/// A page that the URL context tool tried to read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UrlMetadata {
    /// Address of the page.
    pub retrieved_url: String,
    /// Result, such as `URL_RETRIEVAL_STATUS_SUCCESS`.
    pub url_retrieval_status: String,
}

/// Log probabilities of the output tokens.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LogprobsResult {
    /// The token chosen at each step.
    pub chosen_candidates: Vec<LogprobsCandidate>,
    /// The most likely tokens at each step.
    pub top_candidates: Vec<TopLogprobs>,
}

/// The most likely tokens at one step.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TopLogprobs {
    /// Tokens, the most likely first.
    pub candidates: Vec<LogprobsCandidate>,
}

/// A token and its log probability.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LogprobsCandidate {
    /// Text of the token.
    pub token: String,
    /// ID of the token.
    pub token_id: i32,
    /// Log probability of the token.
    #[serde(deserialize_with = "crate::float::required")]
    pub log_probability: f32,
}

/// Safety settings supplied with the request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafetySetting {
    pub category: String,
    pub threshold: String,
}

/// Finish reason for generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum FinishReason {
    #[serde(rename = "FINISH_REASON_UNSPECIFIED")]
    Unspecified,
    #[serde(rename = "STOP")]
    Stop,
    #[serde(rename = "MAX_TOKENS")]
    MaxTokens,
    /// The model reached the segment limit and can continue with a token.
    #[serde(rename = "CONTINUATION", alias = "FINISH_REASON_CONTINUATION")]
    Continuation,
    #[serde(rename = "SAFETY")]
    Safety,
    #[serde(rename = "RECITATION")]
    Recitation,
    #[serde(rename = "BLOCKLIST", alias = "FINISH_REASON_BLOCKLIST")]
    Blocklist,
    #[serde(rename = "PROHIBITED_CONTENT", alias = "FINISH_REASON_PROHIBITED_CONTENT")]
    ProhibitedContent,
    #[serde(rename = "IMAGE_PROHIBITED_CONTENT", alias = "FINISH_REASON_IMAGE_PROHIBITED_CONTENT")]
    ImageProhibitedContent,
    #[serde(rename = "NO_IMAGE", alias = "FINISH_REASON_NO_IMAGE")]
    NoImage,
    #[serde(rename = "SPII", alias = "FINISH_REASON_SPII")]
    SensitivePersonallyIdentifiableInformation,
    #[serde(rename = "MALFORMED_FUNCTION_CALL", alias = "FINISH_REASON_MALFORMED_FUNCTION_CALL")]
    MalformedFunctionCall,
    /// Model Armor blocked the response.
    #[serde(rename = "MODEL_ARMOR")]
    ModelArmor,
    #[serde(rename = "IMAGE_SAFETY")]
    ImageSafety,
    #[serde(rename = "IMAGE_RECITATION")]
    ImageRecitation,
    /// Image generation stopped for another reason.
    #[serde(rename = "IMAGE_OTHER")]
    ImageOther,
    /// The model called a tool that the request does not enable.
    #[serde(rename = "UNEXPECTED_TOOL_CALL")]
    UnexpectedToolCall,
    #[serde(rename = "MALFORMED_RESPONSE")]
    MalformedResponse,
    #[serde(rename = "TOO_MANY_TOOL_CALLS")]
    TooManyToolCalls,
    #[serde(rename = "OTHER")]
    Other,
    #[serde(other)]
    Unknown,
}

/// Generation candidate.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Candidate {
    #[serde(default)]
    pub content: Content,
    #[serde(rename = "finishReason")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<FinishReason>,
    #[serde(rename = "safetyRatings")]
    #[serde(default)]
    pub safety_ratings: Vec<SafetyRating>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<i32>,
    /// Sources that ground this candidate.
    #[serde(rename = "groundingMetadata")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grounding_metadata: Option<GroundingMetadata>,
    /// Details of the finish reason.
    #[serde(rename = "finishMessage")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish_message: Option<String>,
    /// Sources that this candidate quotes.
    #[serde(rename = "citationMetadata")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub citation_metadata: Option<CitationMetadata>,
    /// Pages that the URL context tool read.
    #[serde(rename = "urlContextMetadata")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url_context_metadata: Option<UrlContextMetadata>,
    /// Average log probability of the output tokens.
    #[serde(rename = "avgLogprobs")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default, deserialize_with = "crate::float::optional")]
    pub avg_logprobs: Option<f64>,
    /// Log probabilities of the output tokens.
    #[serde(rename = "logprobsResult")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logprobs_result: Option<LogprobsResult>,
}

impl Candidate {
    /// Get the text of this candidate, if there is any
    ///
    /// Joins all of its text parts and leaves thinking out.
    #[must_use]
    pub fn text(&self) -> Option<String> {
        let mut texts = self.content.parts.iter().filter_map(Part::as_text).peekable();
        texts.peek()?;
        Some(texts.collect())
    }
}
