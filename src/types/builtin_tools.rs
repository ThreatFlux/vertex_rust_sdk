use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Debug output for JSON that can hold a credential: its field names, without
/// any values.
pub(super) struct FieldNames<'a>(pub(super) Option<&'a Map<String, Value>>);

impl fmt::Debug for FieldNames<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let fields = self.0.into_iter().flat_map(Map::keys);
        f.debug_map().entries(fields.map(|name| (name, "[REDACTED]"))).finish()
    }
}

/// URL context tool, which lets the model read web pages that the prompt names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UrlContextTool {}

/// Google Maps tool, which grounds answers in places and routes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleMapsTool {
    /// Kinds of Maps data to use. The service chooses when this is unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grounding_types: Option<GoogleMapsGroundingTypes>,
}

/// Kinds of Google Maps data that the model can use.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoogleMapsGroundingTypes {
    /// Places, with any options for them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub places: Option<Map<String, Value>>,
    /// Routes, with any options for them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routing: Option<Map<String, Value>>,
}

/// Computer use tool, which lets the model operate a browser, phone, or desktop.
///
/// The model asks for each action with a function call that your code runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerUseTool {
    /// What the model operates, such as `ENVIRONMENT_BROWSER`.
    pub environment: String,
    /// Predefined actions that the model may not use.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_predefined_functions: Vec<String>,
    /// Whether to check what is on the screen for prompt injection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_prompt_injection_detection: Option<bool>,
    /// Safety policies to turn off, such as `COMMUNICATION_TOOL`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_safety_policies: Vec<String>,
}

impl ComputerUseTool {
    /// Operate the given environment, such as `ENVIRONMENT_BROWSER`.
    #[must_use]
    pub fn new(environment: impl Into<String>) -> Self {
        Self { environment: environment.into(), ..Self::default() }
    }

    /// Operate a web browser.
    #[must_use]
    pub fn browser() -> Self {
        Self::new("ENVIRONMENT_BROWSER")
    }

    /// Operate a mobile device.
    #[must_use]
    pub fn mobile() -> Self {
        Self::new("ENVIRONMENT_MOBILE")
    }

    /// Operate a desktop computer.
    #[must_use]
    pub fn desktop() -> Self {
        Self::new("ENVIRONMENT_DESKTOP")
    }
}

/// Retrieval tool, which grounds answers in your own data.
///
/// Set one of its sources. Debug output shows only the field names of
/// [`Self::external_api`], because it can hold an API key.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetrievalTool {
    /// A Vertex AI Search data store or app.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertex_ai_search: Option<VertexAiSearch>,
    /// A RAG Engine corpus.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertex_rag_store: Option<VertexRagStore>,
    /// Your own search API, as the JSON that Vertex documents for `ExternalApi`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_api: Option<Value>,
}

impl fmt::Debug for RetrievalTool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RetrievalTool")
            .field("vertex_ai_search", &self.vertex_ai_search)
            .field("vertex_rag_store", &self.vertex_rag_store)
            .field(
                "external_api",
                &self.external_api.as_ref().map(|api| FieldNames(api.as_object())),
            )
            .finish()
    }
}

impl RetrievalTool {
    /// Search a Vertex AI Search data store.
    #[must_use]
    pub fn data_store(datastore: impl Into<String>) -> Self {
        Self::from(VertexAiSearch { datastore: Some(datastore.into()), ..Default::default() })
    }

    /// Search a RAG Engine corpus.
    #[must_use]
    pub fn rag_corpus(corpus: impl Into<String>) -> Self {
        Self::from(VertexRagStore {
            rag_resources: vec![RagResource {
                rag_corpus: Some(corpus.into()),
                rag_file_ids: Vec::new(),
            }],
            ..Default::default()
        })
    }
}

impl From<VertexAiSearch> for RetrievalTool {
    fn from(search: VertexAiSearch) -> Self {
        Self { vertex_ai_search: Some(search), ..Self::default() }
    }
}

impl From<VertexRagStore> for RetrievalTool {
    fn from(store: VertexRagStore) -> Self {
        Self { vertex_rag_store: Some(store), ..Self::default() }
    }
}

/// Vertex AI Search source. Set either a data store or an engine.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VertexAiSearch {
    /// Full resource name of a data store.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datastore: Option<String>,
    /// Full resource name of a search app.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    /// Filter to apply to the search.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    /// Number of results per query, up to 10.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_results: Option<i32>,
    /// Data stores of the engine to search.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data_store_specs: Vec<DataStoreSpec>,
}

/// A data store to search within a search app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataStoreSpec {
    /// Full resource name of the data store.
    pub data_store: String,
    /// Filter to apply to this data store.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
}

/// RAG Engine source.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VertexRagStore {
    /// Corpora or files to search.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rag_resources: Vec<RagResource>,
    /// How many contexts to retrieve and how to filter and rank them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rag_retrieval_config: Option<RagRetrievalConfig>,
}

/// A RAG corpus, or files in it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RagResource {
    /// Full resource name of the corpus.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rag_corpus: Option<String>,
    /// IDs of files in the corpus. Empty means all of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rag_file_ids: Vec<String>,
}

/// Options for retrieving contexts from RAG Engine.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RagRetrievalConfig {
    /// Number of contexts to retrieve.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_k: Option<i32>,
    /// Which contexts to keep.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<RagRetrievalFilter>,
    /// Ranking, as the JSON that Vertex documents for `Ranking`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ranking: Option<Value>,
}

/// Which retrieved contexts to keep.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RagRetrievalFilter {
    /// Keep contexts with a smaller vector distance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vector_distance_threshold: Option<f64>,
    /// Keep contexts with a larger vector similarity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vector_similarity_threshold: Option<f64>,
    /// Filter on document metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_filter: Option<String>,
}

/// Web Grounding for Enterprise, which searches the web without logging
/// customer data.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnterpriseWebSearchTool {
    /// Domains to leave out of the search results.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_domains: Vec<String>,
    /// Phishing confidence from which sites are blocked, such as
    /// `BLOCK_MEDIUM_AND_ABOVE`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocking_confidence: Option<String>,
}

/// Grounding with Parallel web search.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParallelAiSearchTool {
    /// Parallel API key. Leave it out when the project subscribes through
    /// Google Cloud Marketplace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Whether to use the Marketplace product with zero data retention.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_zero_data_retention: Option<bool>,
    /// Any parameters of the Parallel Search API.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub custom_configs: Map<String, Value>,
}

impl fmt::Debug for ParallelAiSearchTool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParallelAiSearchTool")
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("enable_zero_data_retention", &self.enable_zero_data_retention)
            .field("custom_configs", &FieldNames(Some(&self.custom_configs)))
            .finish()
    }
}

/// Grounding with Exa web search.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExaAiSearchTool {
    /// Exa API key.
    pub api_key: String,
    /// Any parameters of the Exa Search API.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub custom_configs: Map<String, Value>,
}

impl fmt::Debug for ExaAiSearchTool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExaAiSearchTool")
            .field("api_key", &"[REDACTED]")
            .field("custom_configs", &FieldNames(Some(&self.custom_configs)))
            .finish()
    }
}

/// Context for retrieval tools, such as where the user is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetrievalConfig {
    /// Location of the user.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lat_lng: Option<LatLng>,
    /// Language of the user, such as `en-US`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language_code: Option<String>,
}

/// A point on the map, in degrees.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct LatLng {
    pub latitude: f64,
    pub longitude: f64,
}
