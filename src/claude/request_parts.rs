//! Options of single content blocks and tools in Claude requests.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::unique_fields::{debug_without_values, settle_fields};

use super::types::{CacheControl, ContentBlock, DocumentSource, MessageRequest, RequestTool};

/// Beta tag that some Claude models need for [`MessageRequest::fast_mode`].
pub const CLAUDE_FAST_MODE_BETA_TAG: &str = "fast-mode-2026-02-01";

/// System prompt of a [`MessageRequest`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum SystemPrompt {
    /// Plain text.
    Text(String),
    /// Text blocks, which can have options such as a cache setting.
    Blocks(Vec<ContentBlock>),
}

impl From<String> for SystemPrompt {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<&str> for SystemPrompt {
    fn from(text: &str) -> Self {
        Self::Text(text.to_string())
    }
}

impl From<Vec<ContentBlock>> for SystemPrompt {
    fn from(blocks: Vec<ContentBlock>) -> Self {
        Self::Blocks(blocks)
    }
}

impl ContentBlock {
    /// Create a tool result from content blocks, such as text and images.
    #[must_use]
    pub fn tool_result_blocks(tool_use_id: impl Into<String>, content: &[Self]) -> Self {
        Self::Other(json!({
            "type": "tool_result",
            "tool_use_id": tool_use_id.into(),
            "content": to_value(content),
        }))
    }

    /// Create a document from plain text.
    #[must_use]
    pub fn text_document(text: impl Into<String>) -> Self {
        Self::Other(json!({
            "type": "document",
            "source": {"type": "text", "media_type": "text/plain", "data": text.into()},
        }))
    }

    /// Create a document from text blocks, which citations refer to one by one.
    #[must_use]
    pub fn content_document(content: &[Self]) -> Self {
        Self::Other(json!({
            "type": "document",
            "source": {"type": "content", "content": to_value(content)},
        }))
    }

    /// Create a document from a PDF or other base64 source.
    #[must_use]
    pub const fn document(source: DocumentSource) -> Self {
        Self::Document { source }
    }

    /// Set a field that this type has no option for.
    ///
    /// The result is a [`Self::Other`] block with the block's whole JSON.
    #[must_use]
    pub fn with_field(self, name: impl Into<String>, value: Value) -> Self {
        Self::Other(set_field(&self, name.into(), value))
    }

    /// End a cached prefix at this block.
    #[must_use]
    pub fn with_cache_control(self, cache_control: &CacheControl) -> Self {
        self.with_field("cache_control", to_value(cache_control))
    }

    /// Set the title of a document.
    #[must_use]
    pub fn with_title(self, title: impl Into<String>) -> Self {
        self.with_field("title", Value::String(title.into()))
    }

    /// Give context about a document that Claude does not cite.
    #[must_use]
    pub fn with_context(self, context: impl Into<String>) -> Self {
        self.with_field("context", Value::String(context.into()))
    }

    /// Choose whether Claude cites a document.
    ///
    /// Claude expects the same setting on every document of a request.
    #[must_use]
    pub fn with_citations(self, enabled: bool) -> Self {
        self.with_field("citations", json!({"enabled": enabled}))
    }
}

impl RequestTool {
    /// The bash tool. Your code runs the commands.
    #[must_use]
    pub fn bash() -> Self {
        Self::Other(json!({"type": "bash_20250124", "name": "bash"}))
    }

    /// The text editor tool. Your code makes the edits.
    ///
    /// Set `max_characters` to shorten the files that Claude views.
    #[must_use]
    pub fn text_editor(max_characters: Option<u32>) -> Self {
        let tool = Self::Other(json!({
            "type": "text_editor_20250728",
            "name": "str_replace_based_edit_tool",
        }));
        match max_characters {
            Some(limit) => tool.with_field("max_characters", limit.into()),
            None => tool,
        }
    }

    /// The memory tool. Your code stores the files.
    #[must_use]
    pub fn memory() -> Self {
        Self::Other(json!({"type": "memory_20250818", "name": "memory"}))
    }

    /// The computer toolset. Your code moves the mouse and takes screenshots.
    ///
    /// Turn a single tool off with
    /// `with_field("configs", json!({"zoom": {"enabled": false}}))`.
    #[must_use]
    pub fn computer_toolset() -> Self {
        Self::Other(json!({"type": "computer_toolset_20260801"}))
    }

    /// The browser toolset. Your code drives the browser.
    #[must_use]
    pub fn browser_toolset() -> Self {
        Self::Other(json!({"type": "browser_toolset_20260801"}))
    }

    /// Set a field that this type has no option for, such as `strict`.
    ///
    /// The result is a [`Self::Other`] tool with the tool's whole JSON.
    #[must_use]
    pub fn with_field(self, name: impl Into<String>, value: Value) -> Self {
        Self::Other(set_field(&self, name.into(), value))
    }

    /// End a cached prefix at this tool.
    #[must_use]
    pub fn with_cache_control(self, cache_control: &CacheControl) -> Self {
        self.with_field("cache_control", to_value(cache_control))
    }
}

debug_without_values!(
    MessageRequest {
        anthropic_version,
        max_tokens,
        messages,
        system,
        temperature,
        top_p,
        top_k,
        stop_sequences,
        stream,
        tools,
        tool_choice,
        thinking,
        metadata,
        cache_control,
        beta,
        output_config,
        citations
    },
    extra_params
);

impl MessageRequest {
    /// Set the system prompt as text blocks, for example to cache part of it.
    ///
    /// Replaces a prompt set with [`Self::system`].
    #[must_use]
    pub fn system_blocks(mut self, blocks: &[ContentBlock]) -> Self {
        self.system = Some(SystemPrompt::Blocks(blocks.to_vec()));
        self
    }

    /// Ask for faster output at a higher price.
    ///
    /// Not every model or project has fast mode.
    #[must_use]
    pub fn fast_mode(self) -> Self {
        self.with_param("speed", json!("fast"))
    }

    /// The same request, with overrides moved to the typed fields that decide
    /// how it is sent.
    pub(crate) fn effective(&self) -> Cow<'_, Self> {
        if self.extra_params.is_empty() {
            return Cow::Borrowed(self);
        }
        let mut request = self.clone();
        settle_fields!(request.extra_params, {
            "beta" => beta,
            "citations" => citations,
            "output_config" => output_config,
            "tools" => tools,
        });
        Cow::Owned(request)
    }
}

fn set_field(part: &(impl Serialize + ?Sized), name: String, value: Value) -> Value {
    let mut fields = match to_value(part) {
        Value::Object(fields) => fields,
        _ => Map::new(),
    };
    fields.insert(name, value);
    Value::Object(fields)
}

/// These types have string keys only, so writing them as JSON cannot fail.
fn to_value(part: &(impl Serialize + ?Sized)) -> Value {
    serde_json::to_value(part).unwrap_or_default()
}
