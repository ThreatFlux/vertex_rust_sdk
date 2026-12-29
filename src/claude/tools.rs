//! Tools that a Claude request offers.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Tool definition for Claude tool use / function calling.
#[allow(clippy::derive_partial_eq_without_eq)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tool {
    /// Unique tool name.
    pub name: String,
    /// Description shown to the model.
    pub description: String,
    /// JSON schema describing the tool input.
    pub input_schema: serde_json::Value,
}

impl Tool {
    /// Create a new tool definition.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: serde_json::Value,
    ) -> Self {
        Self { name: name.into(), description: description.into(), input_schema }
    }
}

/// Supported server-managed tool identifiers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WebSearchToolType {
    /// Google-managed web search on Vertex AI.
    #[serde(rename = "web_search")]
    VertexWebSearch,
    #[serde(rename = "web_search_20250305")]
    #[default]
    WebSearch,
    /// 2026-02-09 variant with dynamic filtering support (4.6 models).
    #[serde(rename = "web_search_20260209")]
    WebSearchV2,
}

/// Location metadata to localize web search results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSearchUserLocation {
    #[serde(rename = "type")]
    pub location_type: WebSearchLocationType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
}

impl WebSearchUserLocation {
    /// Convenience constructor for approximate locations.
    #[must_use]
    pub fn approximate(
        city: impl Into<String>,
        region: impl Into<String>,
        country: impl Into<String>,
        timezone: impl Into<String>,
    ) -> Self {
        Self {
            location_type: WebSearchLocationType::Approximate,
            city: Some(city.into()),
            region: Some(region.into()),
            country: Some(country.into()),
            timezone: Some(timezone.into()),
        }
    }
}

/// Enumerates supported web search location hint types.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebSearchLocationType {
    Approximate,
}

/// Configuration for Anthropic's managed web search tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSearchTool {
    #[serde(rename = "type", default)]
    pub tool_type: WebSearchToolType,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_uses: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_domains: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked_domains: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_location: Option<WebSearchUserLocation>,
}

impl Default for WebSearchTool {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(clippy::missing_const_for_fn)]
impl WebSearchTool {
    /// Create the original versioned web search tool configuration.
    #[must_use]
    pub fn new() -> Self {
        Self {
            tool_type: WebSearchToolType::WebSearch,
            name: "web_search".to_string(),
            max_uses: None,
            allowed_domains: None,
            blocked_domains: None,
            user_location: None,
        }
    }

    /// Create a Google-managed web search tool for Vertex AI.
    /// The project must be permitted to use web search by its organization policy.
    #[must_use]
    pub fn new_vertex() -> Self {
        Self { tool_type: WebSearchToolType::VertexWebSearch, ..Self::new() }
    }

    /// Create a web search tool using the 2026-02-09 variant (for 4.6 models).
    ///
    /// The documentation of Claude on Vertex AI lists only the variant of
    /// [`Self::new`].
    #[must_use]
    pub fn new_v2() -> Self {
        Self {
            tool_type: WebSearchToolType::WebSearchV2,
            name: "web_search".to_string(),
            max_uses: None,
            allowed_domains: None,
            blocked_domains: None,
            user_location: None,
        }
    }

    /// Set the maximum number of search invocations allowed.
    #[must_use]
    pub fn with_max_uses(mut self, max: Option<u8>) -> Self {
        self.max_uses = max;
        self
    }

    /// Restrict searches to the provided domains.
    #[must_use]
    pub fn with_allowed_domains(mut self, domains: Option<Vec<String>>) -> Self {
        self.allowed_domains = domains;
        self
    }

    /// Exclude the provided domains from search.
    #[must_use]
    pub fn with_blocked_domains(mut self, domains: Option<Vec<String>>) -> Self {
        self.blocked_domains = domains;
        self
    }

    /// Localize search results.
    #[must_use]
    pub fn with_user_location(mut self, location: Option<WebSearchUserLocation>) -> Self {
        self.user_location = location;
        self
    }
}

/// Envelope for request tools passed to the Claude API.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum RequestTool {
    /// Custom function defined by the caller.
    Function(Tool),
    /// Managed web search tool.
    WebSearch(WebSearchTool),
    /// Any other tool, or a tool with more options, as its JSON object.
    Other(Value),
}

impl<'de> Deserialize<'de> for RequestTool {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let tool = Value::deserialize(deserializer)?;
        // Use a typed variant only when it holds every field.
        let typed = Tool::deserialize(&tool)
            .map(Self::Function)
            .or_else(|_| WebSearchTool::deserialize(&tool).map(Self::WebSearch));
        Ok(typed
            .ok()
            .filter(|typed| {
                let written = serde_json::to_value(typed).unwrap_or_default();
                tool.as_object().is_some_and(|fields| {
                    fields.iter().all(|(name, value)| value.is_null() || !written[name].is_null())
                })
            })
            .unwrap_or(Self::Other(tool)))
    }
}

impl From<Tool> for RequestTool {
    fn from(tool: Tool) -> Self {
        Self::Function(tool)
    }
}

impl From<WebSearchTool> for RequestTool {
    fn from(tool: WebSearchTool) -> Self {
        Self::WebSearch(tool)
    }
}
