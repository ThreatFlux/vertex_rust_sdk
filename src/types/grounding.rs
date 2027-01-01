use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Google Search tool, which lets the model ground its answer in web results.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleSearchTool {
    /// Domains to leave out of the search results.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_domains: Vec<String>,
    /// Phishing confidence from which sites are blocked, such as
    /// `BLOCK_MEDIUM_AND_ABOVE`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocking_confidence: Option<String>,
    /// Kinds of search to use. The service searches the web when this is unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_types: Option<GoogleSearchTypes>,
}

impl GoogleSearchTool {
    /// Search the web with the service's defaults.
    #[must_use]
    pub const fn new() -> Self {
        Self { exclude_domains: Vec::new(), blocking_confidence: None, search_types: None }
    }

    /// Leave a domain out of the search results.
    #[must_use]
    pub fn exclude_domain(mut self, domain: impl Into<String>) -> Self {
        self.exclude_domains.push(domain.into());
        self
    }

    /// Block sites from this phishing confidence, such as `BLOCK_MEDIUM_AND_ABOVE`.
    #[must_use]
    pub fn with_blocking_confidence(mut self, threshold: impl Into<String>) -> Self {
        self.blocking_confidence = Some(threshold.into());
        self
    }

    /// Choose the kinds of search to use.
    #[must_use]
    pub fn with_search_types(mut self, search_types: GoogleSearchTypes) -> Self {
        self.search_types = Some(search_types);
        self
    }
}

/// Kinds of search that the Google Search tool uses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleSearchTypes {
    /// Text results from the web, with any options for them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub web_search: Option<Map<String, Value>>,
    /// Image results, with any options for them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_search: Option<Map<String, Value>>,
}

impl GoogleSearchTypes {
    /// Search for both web pages and images.
    #[must_use]
    pub fn web_and_images() -> Self {
        Self { web_search: Some(Map::new()), image_search: Some(Map::new()) }
    }
}

/// Options of the retired `googleSearchRetrieval` tool.
///
/// The service has no `disableAttribution` option for search, so the SDK does
/// not send it. Use [`GoogleSearchTool`] to configure Google Search.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GroundingConfig {
    /// Not an option of the service, and not sent.
    #[serde(rename = "disableAttribution", skip_serializing)]
    pub disable_attribution: Option<bool>,
}

impl GroundingConfig {
    /// Create a new grounding config with default settings.
    #[must_use]
    pub const fn new() -> Self {
        Self { disable_attribution: None }
    }

    /// Create grounding config with attribution disabled.
    #[must_use]
    pub const fn without_attribution() -> Self {
        Self { disable_attribution: Some(true) }
    }

    /// Create grounding config with attribution enabled (default).
    #[must_use]
    pub const fn with_attribution() -> Self {
        Self { disable_attribution: Some(false) }
    }
}

/// Grounding metadata in response.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroundingMetadata {
    /// Web search queries performed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub web_search_queries: Option<Vec<String>>,

    /// Image search queries performed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_search_queries: Option<Vec<String>>,

    /// Queries that retrieval tools ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retrieval_queries: Option<Vec<String>>,

    /// Search entry points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_entry_point: Option<SearchEntryPoint>,

    /// Grounding chunks and citations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grounding_chunks: Option<Vec<GroundingChunk>>,

    /// Grounding supports.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grounding_supports: Option<Vec<GroundingSupport>>,

    /// Details of the retrieval, such as the search relevance score.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retrieval_metadata: Option<Value>,

    /// Where to report inappropriate Google Maps content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_flagging_uris: Option<Value>,
}

/// Search entry point for web searches.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchEntryPoint {
    /// Rendered content from the search.
    #[serde(rename = "renderedContent")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rendered_content: Option<String>,

    /// SDK blob containing search metadata.
    #[serde(rename = "sdkBlob")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sdk_blob: Option<String>,
}

/// A source that supports the response.
///
/// The service puts the source in the field for its kind. When a response is
/// read, `uri`, `title`, and `content` are filled from whichever one it is.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(from = "GroundingChunkWire", rename_all = "camelCase")]
pub struct GroundingChunk {
    /// Text of the source, when the service returns it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,

    /// Source URL for this chunk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,

    /// Title of the source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,

    /// A web page, typically from Google Search.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub web: Option<WebSource>,

    /// A document from a retrieval tool, such as Vertex AI Search.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retrieved_context: Option<RetrievedContext>,

    /// A place or route from Google Maps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maps: Option<MapsSource>,

    /// An image search result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageSource>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroundingChunkWire {
    content: Option<String>,
    uri: Option<String>,
    title: Option<String>,
    web: Option<WebSource>,
    retrieved_context: Option<RetrievedContext>,
    maps: Option<MapsSource>,
    image: Option<ImageSource>,
}

impl From<GroundingChunkWire> for GroundingChunk {
    fn from(wire: GroundingChunkWire) -> Self {
        let GroundingChunkWire { content, uri, title, web, retrieved_context, maps, image } = wire;
        let web_fields = web.as_ref().map(|web| (&web.uri, &web.title, &None));
        let context_fields = retrieved_context.as_ref().map(|c| (&c.uri, &c.title, &c.text));
        let maps_fields = maps.as_ref().map(|maps| (&maps.uri, &maps.title, &maps.text));
        let image_fields = image.as_ref().map(|image| (&image.source_uri, &image.title, &None));
        let (source_uri, source_title, source_text) = web_fields
            .or(context_fields)
            .or(maps_fields)
            .or(image_fields)
            .unwrap_or((&None, &None, &None));
        Self {
            content: content.or_else(|| source_text.clone()),
            uri: uri.or_else(|| source_uri.clone()),
            title: title.or_else(|| source_title.clone()),
            web,
            retrieved_context,
            maps,
            image,
        }
    }
}

/// A web page that supports the response.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSource {
    /// Address of the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// Title of the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Domain of the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
}

/// A retrieved document that supports the response.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetrievedContext {
    /// Address of the document.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// Title of the document.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Retrieved text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Resource name of a Vertex AI Search document.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_name: Option<String>,
    /// Details of a RAG Engine chunk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rag_chunk: Option<Value>,
}

/// A Google Maps result that supports the response.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapsSource {
    /// Address of the place on Google Maps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// Name of the place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Text of the place answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Place ID, as `places/{place_id}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place_id: Option<String>,
    /// Reviews and photos behind the place answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place_answer_sources: Option<Value>,
    /// Route information.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<Value>,
}

/// An image search result that supports the response.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageSource {
    /// Address of the page that shows the image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_uri: Option<String>,
    /// Address of the image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_uri: Option<String>,
    /// Title of the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Domain of the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
}

/// A part of the response and the sources that support it.
///
/// The service describes the text in `segment` and gives a score for each
/// source. When a response is read, `start_index`, `end_index`, and `text` are
/// filled from the segment, and `confidence_score` from the first score.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(from = "GroundingSupportWire", rename_all = "camelCase")]
pub struct GroundingSupport {
    /// The supported part of the response.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub segment: Option<GroundingSegment>,

    /// Grounding chunk indices that support this content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grounding_chunk_indices: Option<Vec<i32>>,

    /// Confidence for each entry of `grounding_chunk_indices`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence_scores: Option<Vec<f32>>,

    /// Confidence score for the first source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence_score: Option<f32>,

    /// Start index in the generated content, in bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_index: Option<i32>,

    /// End index in the generated content, in bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_index: Option<i32>,

    /// The text that is supported by grounding.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroundingSupportWire {
    segment: Option<GroundingSegment>,
    grounding_chunk_indices: Option<Vec<i32>>,
    confidence_scores: Option<Vec<f32>>,
    confidence_score: Option<f32>,
    start_index: Option<i32>,
    end_index: Option<i32>,
    text: Option<String>,
}

impl From<GroundingSupportWire> for GroundingSupport {
    fn from(wire: GroundingSupportWire) -> Self {
        let segment = wire.segment.as_ref();
        Self {
            confidence_score: wire
                .confidence_score
                .or_else(|| wire.confidence_scores.as_ref()?.first().copied()),
            // Vertex omits a start index of zero.
            start_index: wire.start_index.or_else(|| segment.map(|s| s.start_index)),
            end_index: wire.end_index.or_else(|| segment.map(|s| s.end_index)),
            text: wire.text.or_else(|| segment?.text.clone()),
            segment: wire.segment,
            grounding_chunk_indices: wire.grounding_chunk_indices,
            confidence_scores: wire.confidence_scores,
        }
    }
}

/// A span of a response part, measured in bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroundingSegment {
    /// Index of the part that holds the segment.
    pub part_index: i32,
    /// First byte of the segment.
    pub start_index: i32,
    /// Byte after the end of the segment.
    pub end_index: i32,
    /// Text of the segment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}
