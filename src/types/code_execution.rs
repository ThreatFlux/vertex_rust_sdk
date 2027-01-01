use serde::{Deserialize, Serialize};

/// Code execution tool configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeExecutionTool {}

impl CodeExecutionTool {
    /// Create a new code execution tool.
    #[must_use]
    pub const fn new() -> Self {
        Self {}
    }
}

impl Default for CodeExecutionTool {
    fn default() -> Self {
        Self::new()
    }
}

/// Programming language for executable code.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Language {
    #[serde(rename = "PYTHON")]
    Python,
    #[default]
    #[serde(rename = "LANGUAGE_UNSPECIFIED")]
    Unspecified,
    /// A language that this version does not know.
    #[serde(untagged)]
    Other(String),
}

/// Executable code part.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExecutableCode {
    /// Opaque ID that the result of this code refers to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Programming language.
    #[serde(default)]
    pub language: Language,
    /// Code to execute.
    #[serde(default)]
    pub code: String,
}

/// Code execution outcome.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Outcome {
    #[serde(rename = "OUTCOME_OK")]
    Ok,
    #[serde(rename = "OUTCOME_FAILED")]
    Failed,
    #[serde(rename = "OUTCOME_DEADLINE_EXCEEDED")]
    DeadlineExceeded,
    #[default]
    #[serde(rename = "OUTCOME_UNSPECIFIED")]
    Unspecified,
    /// An outcome that this version does not know.
    #[serde(untagged)]
    Other(String),
}

/// Code execution result part.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CodeExecutionResult {
    /// ID of the executed code, when the model supplied one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Execution outcome.
    #[serde(default)]
    pub outcome: Outcome,
    /// Output from code execution. Empty when the code printed nothing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub output: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_and_language_round_trip() {
        let tool = CodeExecutionTool::new();
        let encoded = serde_json::to_string(&tool).unwrap();
        assert_eq!(encoded, "{}");

        let code = ExecutableCode {
            language: Language::Python,
            code: "print('hi')".to_string(),
            ..ExecutableCode::default()
        };
        let json = serde_json::to_string(&code).unwrap();
        let decoded: ExecutableCode = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.code, "print('hi')");
        matches!(decoded.language, Language::Python);
    }

    #[test]
    fn outcomes_deserialize() {
        let result: CodeExecutionResult =
            serde_json::from_str(r#"{"outcome":"OUTCOME_FAILED","output":"boom"}"#).unwrap();
        assert!(matches!(result.outcome, Outcome::Failed));
        assert_eq!(result.output, "boom");

        let unspecified: Outcome = serde_json::from_str(r#""OUTCOME_UNSPECIFIED""#).unwrap();
        assert!(matches!(unspecified, Outcome::Unspecified));

        // Vertex omits the output of code that printed nothing.
        let silent: CodeExecutionResult =
            serde_json::from_str(r#"{"outcome":"OUTCOME_BRAND_NEW"}"#).unwrap();
        assert_eq!(silent.outcome, Outcome::Other("OUTCOME_BRAND_NEW".into()));
        assert_eq!(silent.output, "");
    }
}
