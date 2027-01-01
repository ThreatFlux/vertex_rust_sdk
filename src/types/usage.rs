use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Usage metadata surfaced in responses.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UsageMetadata {
    #[serde(rename = "promptTokenCount")]
    #[serde(default)]
    pub prompt_token_count: i32,
    #[serde(rename = "candidatesTokenCount")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidates_token_count: Option<i32>,
    #[serde(rename = "totalTokenCount")]
    #[serde(default)]
    pub total_token_count: i32,
    #[serde(rename = "trafficType")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub traffic_type: Option<String>,
    /// Tokens spent on thinking. These are not part of `candidates_token_count`.
    #[serde(rename = "thoughtsTokenCount")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thoughts_token_count: Option<i32>,
    /// Part of the prompt that came from a cache.
    #[serde(rename = "cachedContentTokenCount")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_content_token_count: Option<i32>,
    /// Tokens that built-in tools added to the prompt.
    #[serde(rename = "toolUsePromptTokenCount")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_use_prompt_token_count: Option<i32>,
    /// Prompt tokens by modality.
    #[serde(rename = "promptTokensDetails")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prompt_tokens_details: Vec<ModalityTokenCount>,
    /// Cached tokens by modality.
    #[serde(rename = "cacheTokensDetails")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cache_tokens_details: Vec<ModalityTokenCount>,
    /// Output tokens by modality.
    #[serde(rename = "candidatesTokensDetails")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates_tokens_details: Vec<ModalityTokenCount>,
    /// Tokens from built-in tools by modality.
    #[serde(rename = "toolUsePromptTokensDetails")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_use_prompt_tokens_details: Vec<ModalityTokenCount>,
    /// Token usage as a map by modality.
    ///
    /// Vertex does not document this field. It reports modalities in the
    /// `*_tokens_details` lists.
    #[serde(rename = "modalityTokenCount")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modality_token_count: Option<HashMap<String, ModalityUsage>>,
}

/// Token usage information for a single modality.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ModalityUsage {
    #[serde(rename = "promptTokenCount")]
    #[serde(default)]
    pub prompt_token_count: i32,
    #[serde(rename = "candidatesTokenCount")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidates_token_count: Option<i32>,
    #[serde(rename = "totalTokenCount")]
    #[serde(default)]
    pub total_token_count: i32,
}

/// Number of tokens of one modality.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModalityTokenCount {
    /// Kind of content, such as `TEXT` or `IMAGE`.
    pub modality: String,
    /// Number of tokens.
    pub token_count: i32,
}
