use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

use crate::unique_fields::{keeps, private_json, FieldNames};

use super::builtin_tools::{
    ComputerUseTool, EnterpriseWebSearchTool, ExaAiSearchTool, GoogleMapsTool,
    ParallelAiSearchTool, RetrievalConfig, RetrievalTool, UrlContextTool,
};
use super::code_execution::CodeExecutionTool;
use super::function_calling::FunctionDeclaration;
use super::grounding::{GoogleSearchTool, GroundingConfig};

/// Function calling mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum FunctionCallingMode {
    #[serde(rename = "AUTO")]
    Auto,
    #[serde(rename = "ANY")]
    Any,
    #[serde(rename = "NONE")]
    None,
    #[serde(rename = "VALIDATED")]
    Validated,
}

/// Function calling configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionCallingConfig {
    pub mode: FunctionCallingMode,
    #[serde(rename = "allowedFunctionNames")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_function_names: Option<Vec<String>>,
}

/// Tool configuration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolConfig {
    /// When and which functions to call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function_calling_config: Option<FunctionCallingConfig>,
    /// Location and language of the user, for Google Maps and retrieval tools.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retrieval_config: Option<RetrievalConfig>,
    /// Whether the reply includes the calls and outputs of tools that Google
    /// runs. Send those parts back on the next turn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_server_side_tool_invocations: Option<bool>,
}

private_json! {
#[serde(untagged)]
ToolJson: Deserialize as "Tool";

/// Tool specification.
///
/// A tool that is read from JSON is [`Self::Other`] when its variant would lose
/// something, such as a new option. Debug output shows only the field names of
/// [`Self::Other`], because such a tool can hold an API key.
#[derive(Clone, Serialize)]
#[non_exhaustive]
pub enum Tool {
    /// Function calling tool.
    FunctionCalling {
        #[serde(rename = "functionDeclarations")]
        function_declarations: Vec<FunctionDeclaration>,
    },
    /// Code execution tool.
    CodeExecution {
        #[serde(rename = "codeExecution")]
        code_execution: CodeExecutionTool,
    },
    /// Google Search tool.
    GoogleSearch {
        #[serde(rename = "googleSearch")]
        google_search: GoogleSearchTool,
    },
    /// Retired Google Search retrieval tool, which current models refuse.
    GoogleSearchRetrieval {
        #[serde(rename = "googleSearchRetrieval")]
        google_search_retrieval: GroundingConfig,
    },
    /// Read web pages that the prompt names.
    UrlContext {
        #[serde(rename = "urlContext")]
        url_context: UrlContextTool,
    },
    /// Google Maps.
    GoogleMaps {
        #[serde(rename = "googleMaps")]
        google_maps: GoogleMapsTool,
    },
    /// Operate a browser, phone, or desktop.
    ComputerUse {
        #[serde(rename = "computerUse")]
        computer_use: ComputerUseTool,
    },
    /// Search your own data with Vertex AI Search or RAG Engine.
    Retrieval { retrieval: RetrievalTool },
    /// Web Grounding for Enterprise.
    EnterpriseWebSearch {
        #[serde(rename = "enterpriseWebSearch")]
        enterprise_web_search: EnterpriseWebSearchTool,
    },
    /// Parallel web search.
    ParallelAiSearch {
        #[serde(rename = "parallelAiSearch")]
        parallel_ai_search: ParallelAiSearchTool,
    },
    /// Exa web search.
    ExaAiSearch {
        #[serde(rename = "exaAiSearch")]
        exa_ai_search: ExaAiSearchTool,
    },
    /// Any other tool, sent as this JSON object.
    Other(Value),
}
}

impl<'de> Deserialize<'de> for Tool {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let json = Value::deserialize(deserializer)?;
        let tool = ToolJson::deserialize(&json).map_err(serde::de::Error::custom)?;
        let written = serde_json::to_value(&tool).map_err(serde::de::Error::custom)?;
        Ok(if keeps(&written, &json, |_, _, _| false) { tool } else { Self::Other(json) })
    }
}

impl fmt::Debug for Tool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, tool): (_, &dyn fmt::Debug) = match self {
            Self::FunctionCalling { function_declarations } => {
                ("FunctionCalling", function_declarations)
            }
            Self::CodeExecution { code_execution } => ("CodeExecution", code_execution),
            Self::GoogleSearch { google_search } => ("GoogleSearch", google_search),
            Self::GoogleSearchRetrieval { google_search_retrieval } => {
                ("GoogleSearchRetrieval", google_search_retrieval)
            }
            Self::UrlContext { url_context } => ("UrlContext", url_context),
            Self::GoogleMaps { google_maps } => ("GoogleMaps", google_maps),
            Self::ComputerUse { computer_use } => ("ComputerUse", computer_use),
            Self::Retrieval { retrieval } => ("Retrieval", retrieval),
            Self::EnterpriseWebSearch { enterprise_web_search } => {
                ("EnterpriseWebSearch", enterprise_web_search)
            }
            Self::ParallelAiSearch { parallel_ai_search } => {
                ("ParallelAiSearch", parallel_ai_search)
            }
            Self::ExaAiSearch { exa_ai_search } => ("ExaAiSearch", exa_ai_search),
            Self::Other(tool) => {
                return f.debug_tuple("Other").field(&FieldNames::of_json(tool)).finish()
            }
        };
        f.debug_tuple(name).field(tool).finish()
    }
}

impl FunctionCallingConfig {
    /// Create AUTO mode configuration.
    #[must_use]
    pub const fn auto() -> Self {
        Self { mode: FunctionCallingMode::Auto, allowed_function_names: None }
    }

    /// Create ANY mode configuration (force function calling).
    #[must_use]
    pub const fn any() -> Self {
        Self { mode: FunctionCallingMode::Any, allowed_function_names: None }
    }

    /// Create ANY mode with specific allowed functions.
    #[must_use]
    pub const fn any_with_functions(function_names: Vec<String>) -> Self {
        Self { mode: FunctionCallingMode::Any, allowed_function_names: Some(function_names) }
    }

    /// Create NONE mode configuration (disable function calling).
    #[must_use]
    pub const fn none() -> Self {
        Self { mode: FunctionCallingMode::None, allowed_function_names: None }
    }

    /// Create VALIDATED mode configuration.
    #[must_use]
    pub const fn validated() -> Self {
        Self { mode: FunctionCallingMode::Validated, allowed_function_names: None }
    }

    /// Create VALIDATED mode with specific allowed functions.
    #[must_use]
    pub const fn validated_with_functions(function_names: Vec<String>) -> Self {
        Self { mode: FunctionCallingMode::Validated, allowed_function_names: Some(function_names) }
    }
}

impl ToolConfig {
    /// Create tool config with AUTO mode.
    #[must_use]
    pub const fn auto() -> Self {
        Self::with_config(FunctionCallingConfig::auto())
    }

    /// Create tool config with ANY mode (force function calling).
    #[must_use]
    pub const fn any() -> Self {
        Self::with_config(FunctionCallingConfig::any())
    }

    /// Create tool config with NONE mode (disable function calling).
    #[must_use]
    pub const fn none() -> Self {
        Self::with_config(FunctionCallingConfig::none())
    }

    /// Create tool config with VALIDATED mode.
    #[must_use]
    pub const fn validated() -> Self {
        Self::with_config(FunctionCallingConfig::validated())
    }

    /// Create tool config with custom function calling config.
    #[must_use]
    pub const fn with_config(config: FunctionCallingConfig) -> Self {
        Self {
            function_calling_config: Some(config),
            retrieval_config: None,
            include_server_side_tool_invocations: None,
        }
    }

    /// Set the location and language of the user.
    #[must_use]
    pub fn with_retrieval_config(mut self, retrieval_config: RetrievalConfig) -> Self {
        self.retrieval_config = Some(retrieval_config);
        self
    }

    /// Choose whether the reply includes the calls and outputs of tools that
    /// Google runs.
    #[must_use]
    pub const fn with_server_side_tool_invocations(mut self, include: bool) -> Self {
        self.include_server_side_tool_invocations = Some(include);
        self
    }
}

impl Tool {
    /// Create a function calling tool.
    #[must_use]
    pub const fn function_calling(function_declarations: Vec<FunctionDeclaration>) -> Self {
        Self::FunctionCalling { function_declarations }
    }

    /// Create a code execution tool.
    #[must_use]
    pub const fn code_execution() -> Self {
        Self::CodeExecution { code_execution: CodeExecutionTool::new() }
    }

    /// Create a Google Search tool.
    #[must_use]
    pub const fn google_search() -> Self {
        Self::google_search_with(GoogleSearchTool::new())
    }

    /// Create a Google Search tool with options.
    #[must_use]
    pub const fn google_search_with(google_search: GoogleSearchTool) -> Self {
        Self::GoogleSearch { google_search }
    }

    /// Create a Google Search tool.
    ///
    /// The service has no attribution option, so the configuration has no
    /// effect.
    #[must_use]
    #[deprecated(
        since = "2.0.0",
        note = "use `Tool::google_search_with`; the service has no attribution option"
    )]
    pub const fn google_search_with_config(_config: GroundingConfig) -> Self {
        Self::google_search()
    }

    /// Let the model read web pages that the prompt names.
    #[must_use]
    pub const fn url_context() -> Self {
        Self::UrlContext { url_context: UrlContextTool {} }
    }

    /// Ground answers in Google Maps.
    #[must_use]
    pub fn google_maps() -> Self {
        Self::GoogleMaps { google_maps: GoogleMapsTool::default() }
    }

    /// Let the model operate a computer.
    #[must_use]
    pub const fn computer_use(computer_use: ComputerUseTool) -> Self {
        Self::ComputerUse { computer_use }
    }

    /// Ground answers in your own data.
    #[must_use]
    pub const fn retrieval(retrieval: RetrievalTool) -> Self {
        Self::Retrieval { retrieval }
    }

    /// Search the web with Web Grounding for Enterprise.
    #[must_use]
    pub fn enterprise_web_search() -> Self {
        Self::EnterpriseWebSearch { enterprise_web_search: EnterpriseWebSearchTool::default() }
    }
}
