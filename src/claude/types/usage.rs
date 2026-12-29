//! Token usage of a reply.

use crate::claude::citations::null_as_default;
use serde::{Deserialize, Serialize};

/// Token usage metadata returned by Anthropic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Usage {
    #[serde(default, deserialize_with = "null_as_default")]
    pub input_tokens: u32,
    #[serde(default)]
    pub output_tokens: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_creation_input_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_input_tokens: Option<u32>,
    /// Tokens written to the cache, by how long they are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_creation: Option<CacheCreation>,
    /// Part of `output_tokens` that was spent on thinking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens_details: Option<OutputTokensDetails>,
    /// Requests made by server tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_tool_use: Option<ServerToolUsage>,
    /// Capacity tier that served the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_tier: Option<String>,
    /// Inference speed that served the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<String>,
}

/// Cache writes by how long the entries are kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheCreation {
    /// Tokens kept for 5 minutes.
    pub ephemeral_5m_input_tokens: u32,
    /// Tokens kept for 1 hour.
    pub ephemeral_1h_input_tokens: u32,
}

/// Breakdown of the output tokens.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputTokensDetails {
    /// Tokens spent on thinking.
    pub thinking_tokens: u32,
}

/// Requests made by server tools.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerToolUsage {
    /// Number of web searches.
    pub web_search_requests: u32,
    /// Number of web fetches.
    pub web_fetch_requests: u32,
}

impl Usage {
    #[must_use]
    pub const fn total(&self) -> u32 {
        let cache_creation_input_tokens = match self.cache_creation_input_tokens {
            Some(tokens) => tokens,
            None => 0,
        };
        let cache_read_input_tokens = match self.cache_read_input_tokens {
            Some(tokens) => tokens,
            None => 0,
        };

        self.input_tokens
            + self.output_tokens
            + cache_creation_input_tokens
            + cache_read_input_tokens
    }
}
