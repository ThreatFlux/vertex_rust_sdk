use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::unique_fields::{private_json, unique_fields};

/// Function call sent to the model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionCall {
    /// Opaque ID to return with the response when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub args: HashMap<String, serde_json::Value>,
}

/// Function response returned by the model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionResponse {
    /// ID of the corresponding function call, when supplied by the model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub response: serde_json::Value,
}

impl FunctionResponse {
    /// Construct a response with the name and ID required for this call.
    #[must_use]
    pub fn for_call(call: &FunctionCall, response: serde_json::Value) -> Self {
        Self { id: call.id.clone(), name: call.name.clone(), response }
    }
}

/// Function declaration for tool use.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionDeclaration {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

private_json! {
#[serde(rename_all = "camelCase")]
ToolCallJson: Serialize as "ToolCall";

/// Call to a tool that Google runs, such as Google Search.
///
/// Replies hold these when the request sets
/// `includeServerSideToolInvocations`. Send them back unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ToolCall {
    /// ID that the matching [`ToolResponse`] refers to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Kind of tool, such as `GOOGLE_SEARCH_WEB`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_type: Option<String>,
    /// Arguments of the call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<serde_json::Value>,
    /// Fields that this version does not know.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}
}

unique_fields!(ToolCall, ToolCallJson, extra);

private_json! {
#[serde(rename_all = "camelCase")]
ToolResponseJson: Serialize as "ToolResponse";

/// Output of a tool that Google runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ToolResponse {
    /// ID of the matching [`ToolCall`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Kind of tool, such as `GOOGLE_SEARCH_WEB`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_type: Option<String>,
    /// Output of the tool.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response: Option<serde_json::Value>,
    /// Fields that this version does not know.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}
}

unique_fields!(ToolResponse, ToolResponseJson, extra);
