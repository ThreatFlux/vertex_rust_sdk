use serde::{Deserialize, Serialize};

use super::content::{Content, Part};
use super::grounding::GroundingMetadata;

/// Safety rating returned with model output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafetyRating {
    pub category: String,
    pub probability: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<bool>,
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
