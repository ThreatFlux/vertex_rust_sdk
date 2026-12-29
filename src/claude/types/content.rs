//! Content of messages: text, media, documents and tool calls.

use crate::claude::citations::{null_as_default, Citation};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Multimodal content blocks supported by Claude.
///
/// Reading a reply never fails because of a block that this version does not
/// know, or knows in another shape. Such a block is kept in [`Self::Other`].
#[allow(clippy::derive_partial_eq_without_eq)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", remote = "Self")]
#[non_exhaustive]
pub enum ContentBlock {
    /// Plain text content.
    Text {
        text: String,
        #[serde(
            default,
            deserialize_with = "null_as_default",
            skip_serializing_if = "Vec::is_empty"
        )]
        citations: Vec<Citation>,
    },
    /// Inline image encoded as base64.
    Image { source: ImageSource },
    /// Inline document (e.g., PDF) encoded as base64.
    Document { source: DocumentSource },
    /// Request for a tool/function invocation.
    ToolUse { id: String, name: String, input: serde_json::Value },
    /// Result returned from an executed tool.
    ToolResult {
        tool_use_id: String,
        content: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        is_error: Option<bool>,
    },
    /// Invocation of a server-managed tool (e.g., `web_search`).
    ServerToolUse {
        id: String,
        name: String,
        #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
        input: serde_json::Value,
    },
    /// Result payload from a server tool invocation.
    WebSearchToolResult { tool_use_id: String, content: WebSearchToolContent },
    /// Extended thinking content block.
    Thinking {
        thinking: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        signature: Option<String>,
    },
    /// Encrypted thinking that Claude withheld. Send it back unchanged.
    RedactedThinking { data: String },
    /// Any other block, as its complete JSON object.
    #[serde(untagged)]
    Other(Value),
}

impl Serialize for ContentBlock {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Self::serialize(self, serializer)
    }
}

impl<'de> Deserialize<'de> for ContentBlock {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let block = Value::deserialize(deserializer)?;
        // A toolset call only makes sense together with the toolset's name, and
        // a call that came from code only together with its caller.
        if block.get("toolset_name").is_some_and(|name| !name.is_null())
            || block["caller"]["type"].as_str().is_some_and(|caller| caller != "direct")
            || has_request_options(&block)
        {
            return Ok(Self::Other(block));
        }
        Self::deserialize(block).map_err(serde::de::Error::custom)
    }
}

impl ContentBlock {
    /// Convenience helper for creating text blocks.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into(), citations: Vec::new() }
    }

    /// Convenience helper for creating tool result blocks.
    #[must_use]
    pub fn tool_result(tool_use_id: impl Into<String>, content: Option<String>) -> Self {
        Self::ToolResult { tool_use_id: tool_use_id.into(), content, is_error: Some(false) }
    }

    /// Convenience helper for creating error tool results.
    #[must_use]
    pub fn tool_error(tool_use_id: impl Into<String>, message: impl Into<String>) -> Self {
        Self::ToolResult {
            tool_use_id: tool_use_id.into(),
            content: Some(message.into()),
            is_error: Some(true),
        }
    }

    /// Extract text content if present.
    #[must_use]
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text { text, .. } => Some(text),
            Self::Other(block) if block["type"] == "text" => block["text"].as_str(),
            _ => None,
        }
    }

    /// Get the ID, name, and input of a tool call.
    ///
    /// This also covers calls to the tools of a toolset, which are
    /// [`Self::Other`] blocks. See [`Self::toolset_name`].
    #[must_use]
    pub fn as_tool_use(&self) -> Option<(&str, &str, &Value)> {
        match self {
            Self::ToolUse { id, name, input } => Some((id, name, input)),
            Self::Other(block) if block["type"] == "tool_use" => {
                Some((block["id"].as_str()?, block["name"].as_str()?, &block["input"]))
            }
            _ => None,
        }
    }

    /// Get the name of the toolset that a tool call belongs to.
    #[must_use]
    pub fn toolset_name(&self) -> Option<&str> {
        match self {
            Self::Other(block) => block["toolset_name"].as_str(),
            _ => None,
        }
    }
}

/// Whether a block that was meant for a request has options without a field.
fn has_request_options(block: &Value) -> bool {
    let options: &[&str] = if block["type"] == "document" {
        &["cache_control", "citations", "context", "title"]
    } else {
        &["cache_control"]
    };
    options.iter().any(|option| block.get(option).is_some_and(|value| !value.is_null()))
}

/// Collection returned from a web search tool invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WebSearchToolContent {
    /// Successful search results.
    Results(Vec<WebSearchResult>),
    /// Error reported by the web search subsystem.
    Error(WebSearchToolError),
}

/// Individual web search result entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSearchResult {
    #[serde(rename = "type")]
    pub result_type: String,
    pub url: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encrypted_content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_age: Option<String>,
}

/// Error payload returned when web search fails.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSearchToolError {
    #[serde(rename = "type")]
    pub error_type: String,
    pub error_code: WebSearchErrorCode,
}

/// Enumerates error codes returned by the web search tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum WebSearchErrorCode {
    TooManyRequests,
    InvalidInput,
    InvalidToolInput,
    MaxUsesExceeded,
    QueryTooLong,
    RequestTooLarge,
    Unavailable,
    /// A code that this version does not know.
    #[serde(untagged)]
    Other(String),
}

/// Image payload supported by Claude messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ImageSource {
    /// Base64 encoded bytes of an image or PDF page.
    Base64 { media_type: String, data: String },
}

impl ImageSource {
    /// Create from a media type and base64 string.
    #[must_use]
    pub fn base64(media_type: impl Into<String>, data: impl Into<String>) -> Self {
        Self::Base64 { media_type: media_type.into(), data: data.into() }
    }

    /// Encode raw bytes to base64 content.
    #[must_use]
    pub fn from_bytes(media_type: impl Into<String>, bytes: &[u8]) -> Self {
        use base64::prelude::*;
        let encoded = BASE64_STANDARD.encode(bytes);
        Self::Base64 { media_type: media_type.into(), data: encoded }
    }
}

/// Document payload supported by Claude messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DocumentSource {
    /// Base64 encoded bytes of a document (e.g., PDF).
    Base64 { media_type: String, data: String },
}

impl DocumentSource {
    /// Create from a media type and base64 string.
    #[must_use]
    pub fn base64(media_type: impl Into<String>, data: impl Into<String>) -> Self {
        Self::Base64 { media_type: media_type.into(), data: data.into() }
    }

    /// Encode raw bytes to base64 content.
    #[must_use]
    pub fn from_bytes(media_type: impl Into<String>, bytes: &[u8]) -> Self {
        use base64::prelude::*;
        let encoded = BASE64_STANDARD.encode(bytes);
        Self::Base64 { media_type: media_type.into(), data: encoded }
    }
}
