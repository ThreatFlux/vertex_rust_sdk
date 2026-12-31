use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::code_execution::{CodeExecutionResult, ExecutableCode, Language, Outcome};
use super::config::MediaResolution;
use super::function_calling::{FunctionCall, FunctionResponse, ToolCall, ToolResponse};

/// Thinking content from models with thinking mode enabled.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThinkingPart {
    /// The thinking content/process text.
    pub content: String,
}

/// Content part - can be text, file data, function call, code execution, or thinking.
///
/// Reading a reply never fails because of a part that this version does not
/// know. Such a part is kept in [`Self::Other`].
///
/// A part of a reply with annotations, or with a field that this version does
/// not know, is [`Self::Annotated`] and goes back to Vertex unchanged. Read
/// parts with accessors such as [`Self::as_text`] and
/// [`Self::as_function_call`], which look inside it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged, remote = "Self")]
#[non_exhaustive]
pub enum Part {
    /// A content part with thought, speech, or media metadata, or with fields
    /// that this version does not know.
    Annotated(AnnotatedPart),

    /// Text content.
    Text { text: String },

    /// Inline data content.
    InlineData {
        #[serde(rename = "inlineData")]
        inline_data: InlineData,
    },

    /// File data content.
    FileData {
        #[serde(rename = "fileData")]
        file_data: FileData,
    },

    /// Function call.
    FunctionCall {
        #[serde(rename = "functionCall")]
        function_call: FunctionCall,
    },

    /// Function response.
    FunctionResponse {
        #[serde(rename = "functionResponse")]
        function_response: FunctionResponse,
    },

    /// Executable code.
    ExecutableCode {
        #[serde(rename = "executableCode")]
        executable_code: ExecutableCode,
    },

    /// Code execution result.
    CodeExecutionResult {
        #[serde(rename = "codeExecutionResult")]
        code_execution_result: CodeExecutionResult,
    },

    /// Thinking process content.
    Thinking {
        #[serde(rename = "thought")]
        thought: String,
    },

    /// Call to a tool that Google runs.
    ToolCall {
        #[serde(rename = "toolCall")]
        tool_call: ToolCall,
    },

    /// Output of a tool that Google runs.
    ToolResponse {
        #[serde(rename = "toolResponse")]
        tool_response: ToolResponse,
    },

    /// Any other part, as its complete JSON object.
    Other(Value),
}

impl Serialize for Part {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Self::serialize(self, serializer)
    }
}

impl<'de> Deserialize<'de> for Part {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let json = Value::deserialize(deserializer)?;
        let part = Self::deserialize(&json).map_err(serde::de::Error::custom)?;
        if matches!(part, Self::Other(_)) || keeps(&to_json(&part), &json) {
            return Ok(part);
        }
        let mut annotated = part.into_annotated();
        annotated.original = Some(json);
        Ok(Self::Annotated(annotated))
    }
}

/// Whether `written` has everything that `original` has.
fn keeps(written: &Value, original: &Value) -> bool {
    match (written, original) {
        (Value::Object(written), Value::Object(original)) => {
            original.iter().all(|(name, value)| {
                value.is_null() || written.get(name).is_some_and(|written| keeps(written, value))
            })
        }
        _ => written == original,
    }
}

impl Part {
    /// Create a text part.
    #[must_use]
    pub fn text<S: Into<String>>(text: S) -> Self {
        Self::Text { text: text.into() }
    }

    /// Create an inline data part.
    #[must_use]
    pub fn inline_data<D: Into<String>, M: Into<String>>(data: D, mime_type: M) -> Self {
        Self::InlineData {
            inline_data: InlineData { data: data.into(), mime_type: mime_type.into() },
        }
    }

    /// Create a file data part.
    #[must_use]
    pub const fn file_data(file_uri: String, mime_type: String) -> Self {
        Self::FileData { file_data: FileData { file_uri, mime_type } }
    }

    /// Create an executable code part.
    #[must_use]
    pub const fn executable_code(language: Language, code: String) -> Self {
        Self::ExecutableCode { executable_code: ExecutableCode { id: None, language, code } }
    }

    /// Create a code execution result part.
    #[must_use]
    pub const fn code_execution_result(outcome: Outcome, output: String) -> Self {
        Self::CodeExecutionResult {
            code_execution_result: CodeExecutionResult { id: None, outcome, output },
        }
    }

    /// Create a thinking part.
    #[must_use]
    pub fn thinking<S: Into<String>>(thought: S) -> Self {
        Self::Thinking { thought: thought.into() }
    }

    /// Create a text-to-speech part with an optional speaker and speaking style.
    #[must_use]
    pub fn speech_text(text: impl Into<String>, metadata: SpeechMetadata) -> Self {
        Self::text(text).annotate(|part| part.speech_metadata = Some(to_json(metadata)))
    }

    /// The opaque thought signature to preserve when sending this part back to Vertex.
    #[must_use]
    pub fn thought_signature(&self) -> Option<&str> {
        match self {
            Self::Annotated(part) => part.metadata.thought_signature.as_ref()?.as_str(),
            _ => None,
        }
    }

    /// Access normal text, excluding model thinking summaries.
    #[must_use]
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text { text } => Some(text),
            Self::Annotated(part) if part.metadata.is_answer() => part
                .part
                .as_deref()
                .and_then(Self::as_text)
                .or_else(|| part.metadata.audio_transcription.as_ref()?.get("text")?.as_str()),
            _ => None,
        }
    }

    /// Access a model thinking summary.
    #[must_use]
    pub fn as_thinking(&self) -> Option<&str> {
        match self {
            Self::Thinking { thought } => Some(thought),
            Self::Annotated(part) => match part.metadata.thought.as_ref()? {
                Value::Bool(true) => part.part.as_deref()?.as_text(),
                Value::String(thought) => Some(thought),
                _ => None,
            },
            _ => None,
        }
    }

    /// Access transcription details such as speaker labels and word timings.
    #[must_use]
    pub const fn audio_transcription(&self) -> Option<&Value> {
        match self {
            Self::Annotated(part) => part.metadata.audio_transcription.as_ref(),
            _ => None,
        }
    }

    /// Use only a section of a video, or sample it at another frame rate.
    #[must_use]
    pub fn with_video_metadata(self, metadata: VideoMetadata) -> Self {
        self.annotate(|part| part.video_metadata = Some(to_json(metadata)))
    }

    /// Set how closely the model looks at this image, video, or document.
    #[must_use]
    pub fn with_media_resolution(self, level: MediaResolution) -> Self {
        self.annotate(|part| part.media_resolution = Some(json!({ "level": level })))
    }

    /// Set how the model processes this video: `STATIC` or `AGENTIC`.
    #[must_use]
    pub fn with_media_processing(self, strategy: impl Into<String>) -> Self {
        self.annotate(|part| part.media_processing = Some(Value::String(strategy.into())))
    }

    /// Set how the model uses this input image: `BASE_IMAGE` or `MASK`.
    #[must_use]
    pub fn with_image_reference_type(self, reference_type: impl Into<String>) -> Self {
        let metadata = json!({ "referenceType": reference_type.into() });
        self.annotate(|part| part.image_metadata = Some(metadata))
    }

    /// Use only some pages or layers of a document.
    #[must_use]
    pub fn with_document_metadata(self, metadata: DocumentMetadata) -> Self {
        self.annotate(|part| part.document_metadata = Some(to_json(metadata)))
    }

    /// Use only some sheets, cells, or layers of a spreadsheet.
    #[must_use]
    pub fn with_spreadsheet_metadata(self, metadata: SpreadsheetMetadata) -> Self {
        self.annotate(|part| part.spreadsheet_metadata = Some(to_json(metadata)))
    }

    /// Use only a section of an audio recording.
    #[must_use]
    pub fn with_audio_metadata(self, metadata: AudioMetadata) -> Self {
        self.annotate(|part| part.audio_metadata = Some(to_json(metadata)))
    }

    fn annotate(self, set: impl FnOnce(&mut PartMetadata)) -> Self {
        let mut annotated = self.into_annotated();
        set(&mut annotated.metadata);
        Self::Annotated(annotated)
    }

    fn into_annotated(self) -> AnnotatedPart {
        match self {
            Self::Annotated(annotated) => annotated,
            part => AnnotatedPart {
                metadata: Box::default(),
                part: Some(Box::new(part)),
                original: None,
            },
        }
    }

    fn payload(&self) -> Option<&Self> {
        match self {
            Self::Annotated(part) => part.part.as_deref(),
            _ => Some(self),
        }
    }
}

macro_rules! payload_accessors {
    ($($(#[$doc:meta])* $accessor:ident: $variant:ident { $field:ident } -> $type:ty;)+) => {
        impl Part {
            $($(#[$doc])*
            #[must_use]
            pub fn $accessor(&self) -> Option<&$type> {
                match self.payload()? {
                    Self::$variant { $field } => Some($field),
                    _ => None,
                }
            })+
        }
    };
}

payload_accessors! {
    /// Access a function call, including any call ID.
    as_function_call: FunctionCall { function_call } -> FunctionCall;
    /// Access the response to a function call.
    as_function_response: FunctionResponse { function_response } -> FunctionResponse;
    /// Access generated or supplied inline media, including images and audio.
    as_inline_data: InlineData { inline_data } -> InlineData;
    /// Access a reference to a file.
    as_file_data: FileData { file_data } -> FileData;
    /// Access code that the model wrote and ran.
    as_executable_code: ExecutableCode { executable_code } -> ExecutableCode;
    /// Access the result of code that the model ran.
    as_code_execution_result: CodeExecutionResult { code_execution_result } -> CodeExecutionResult;
    /// Access a call to a tool that Google runs.
    as_tool_call: ToolCall { tool_call } -> ToolCall;
    /// Access the output of a tool that Google runs.
    as_tool_response: ToolResponse { tool_response } -> ToolResponse;
}

/// A part with its model-provided metadata retained for subsequent turns.
#[derive(Debug, Clone, Deserialize)]
#[serde(try_from = "AnnotatedPartWire")]
pub struct AnnotatedPart {
    metadata: Box<PartMetadata>,
    part: Option<Box<Part>>,
    /// The part as Vertex sent it, when it has fields that `part` leaves out.
    original: Option<Value>,
}

impl Serialize for AnnotatedPart {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let part = self.original.clone().unwrap_or_else(|| to_json(&self.part));
        let mut fields = part.as_object().cloned().unwrap_or_default();
        if let Value::Object(metadata) = to_json(&self.metadata) {
            fields.extend(metadata);
        }
        fields.serialize(serializer)
    }
}

#[derive(Deserialize)]
struct AnnotatedPartWire {
    #[serde(flatten)]
    metadata: Box<PartMetadata>,
    #[serde(flatten, deserialize_with = "deserialize_payload")]
    part: Option<Box<Part>>,
}

impl TryFrom<AnnotatedPartWire> for AnnotatedPart {
    type Error = &'static str;

    fn try_from(wire: AnnotatedPartWire) -> Result<Self, Self::Error> {
        if wire.part.is_none() && wire.metadata.is_only_thought_text() {
            return Err("the thought is the content of the part");
        }
        Ok(Self { metadata: wire.metadata, part: wire.part, original: None })
    }
}

// The types of this module always have a JSON form.
fn to_json(value: impl Serialize) -> Value {
    serde_json::to_value(value).unwrap_or_default()
}

// Read through a JSON object to keep the recursive part on a single deserializer
// type when flattened.
fn deserialize_payload<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Box<Part>>, D::Error> {
    let payload = serde_json::Map::deserialize(deserializer)?;
    if payload.is_empty() {
        return Ok(None);
    }
    let part = Part::deserialize(Value::Object(payload)).map_err(serde::de::Error::custom)?;
    Ok(Some(Box::new(part)))
}

// Annotations stay JSON, so one that this version does not know is kept and can't
// turn a thought into answer text.
macro_rules! part_metadata {
    ($($field:ident),+ $(,)?) => {
        #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase", try_from = "PartMetadataWire")]
        struct PartMetadata {
            $(#[serde(skip_serializing_if = "Option::is_none")]
            $field: Option<Value>,)+
        }

        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct PartMetadataWire {
            $($field: Option<Value>,)+
        }

        impl TryFrom<PartMetadataWire> for PartMetadata {
            type Error = &'static str;

            fn try_from(wire: PartMetadataWire) -> Result<Self, Self::Error> {
                if $(wire.$field.is_none())&&+ {
                    return Err("part has no annotations");
                }
                Ok(Self { $($field: wire.$field),+ })
            }
        }
    };
}

part_metadata! {
    thought_signature,
    thought,
    speech_metadata,
    audio_transcription,
    video_metadata,
    media_resolution,
    media_processing,
    image_metadata,
    document_metadata,
    spreadsheet_metadata,
    audio_metadata,
}

impl PartMetadata {
    /// Whether this is the whole of a [`Part::Thinking`].
    fn is_only_thought_text(&self) -> bool {
        matches!(&self.thought, Some(Value::String(_)))
            && Self { thought: None, ..self.clone() } == Self::default()
    }

    /// Whether the part belongs to the answer, not to the model's thinking.
    fn is_answer(&self) -> bool {
        self.thought.as_ref().is_none_or(|thought| *thought == json!(false))
    }
}

/// Which section of a video to use, and how to sample it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoMetadata {
    /// Start of the section, such as `10s`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_offset: Option<String>,
    /// End of the section, such as `25.5s`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_offset: Option<String>,
    /// Frames per second to look at, up to 24. Vertex uses 1 by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps: Option<f64>,
    /// Layers to use: `FRAMES`, `AUDIO`, or `TRANSCRIPT`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content_layers: Vec<String>,
}

/// Which pages and layers of a document to use.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentMetadata {
    /// First page, counted from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_page: Option<i32>,
    /// Last page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_page: Option<i32>,
    /// Layers to use: `PAGE_IMAGE` or `PAGE_TEXT`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content_layers: Vec<String>,
}

/// Which cells and layers of a spreadsheet to use.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpreadsheetMetadata {
    /// Sheet to use, counted from 1. Vertex uses all of them by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet_index: Option<i32>,
    /// Cells to use, such as `A1:D10`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible_cells: Option<String>,
    /// Layers to use: `DATA`, `FORMULAS`, or `VISUAL`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content_layers: Vec<String>,
}

/// Which section of an audio recording to use.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioMetadata {
    /// Start of the section, such as `10s`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_offset: Option<String>,
    /// End of the section, such as `25.5s`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_offset: Option<String>,
}

/// Directions for a Gemini text-to-speech segment.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SpeechMetadata {
    /// Speaker name matching the speech configuration for multi-speaker audio.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
    /// Natural-language directions for how to speak this segment.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}

/// File data for multimodal content.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileData {
    #[serde(rename = "fileUri")]
    pub file_uri: String,
    #[serde(rename = "mimeType")]
    pub mime_type: String,
}

/// Inline data for multimodal content.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InlineData {
    #[serde(rename = "mimeType")]
    pub mime_type: String,
    pub data: String,
}

/// Content with role and parts.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Content {
    /// Role of the content (user, model, system).
    #[serde(default)]
    pub role: String,
    /// Parts of the content.
    #[serde(default)]
    pub parts: Vec<Part>,
}

impl Content {
    /// Create user content with text.
    #[must_use]
    pub fn user_text<S: Into<String>>(text: S) -> Self {
        Self { role: "user".to_string(), parts: vec![Part::text(text)] }
    }

    /// Create model content with text.
    #[must_use]
    pub fn model_text<S: Into<String>>(text: S) -> Self {
        Self { role: "model".to_string(), parts: vec![Part::text(text)] }
    }

    /// Create system content with text.
    #[must_use]
    pub fn system_text<S: Into<String>>(text: S) -> Self {
        Self { role: "system".to_string(), parts: vec![Part::text(text)] }
    }
}
