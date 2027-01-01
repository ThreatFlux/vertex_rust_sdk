# API coverage and scope

This document maps the crate's public Rust surface to the operations it
implements. It is derived from the source tree and is intentionally separate
from provider model catalogs, quotas, and regional availability.

> [!NOTE]
> "Implemented" means the SDK contains a typed request path and response
> handling for the operation. It does not mean every model supports that
> operation or that a project is entitled to use it.

The [2.0 migration guide](2.0-migration.md) lists the breaking changes of
release 2.0. See also the [known limitations](#known-limitations) and
[scope boundaries](#scope-boundaries).

## Implemented surface

| Capability | Public entry points | Endpoint shape | Notes |
| --- | --- | --- | --- |
| Client construction | `VertexClient`, `VertexClientBuilder`, `Config` | N/A | Async client with timeout, retry, project and region settings. `Config::api_version` applies to content generation and token counting; other operations choose their version. Models have [default locations](configuration.md#publisher-and-model-routing) that settings can override |
| Authentication | `AuthProvider`, `from_env`, `EnvAuth`, `CredentialFileAuth`, `ServiceAccountAuth`, `ApplicationDefaultCredentials` | OAuth token, token exchange, impersonation and metadata endpoints | Bearer-token authentication with user, service account, impersonated and federated credential files, including the one that gcloud writes. Sends the quota project. No federation from AWS, an executable or a certificate. The order is in the [configuration guide](configuration.md#authentication) |
| Content generation | `generate_content`, `GenerateContentRequest` | `:generateContent` | Supports thinking levels, response formats, multimodal output, labels, Model Armor and options on media parts. `with_extra` sends other fields. Replies report block reasons, usage by modality, citations and log probabilities. Replay original model `Content` to preserve thought signatures. Gemini 4 long decodes use `generate_content_segment` with the returned continuation token |
| Content streaming | `stream_generate_content`, `ChatStream`, `SseParser` | `:streamGenerateContent?alt=sse` | Use `stream_generate_content_segment` for Gemini 4 continuation over SSE |
| Function calling | `FunctionBuilder`, `generate_with_functions`, `execute_function_calling_flow` | `:generateContent` | Explicit caller callback with one follow-up that preserves thought signatures and call IDs |
| Structured output | `GenerationConfig`, `ResponseFormat`, `GenerateContentResponse::json_as` | `:generateContent` | Request schema support and typed response decoding |
| Built-in tools | `Tool`, `GoogleSearchTool`, `RetrievalTool`, `ComputerUseTool`, `ToolConfig` | `:generateContent` | Google Search, URL context, Google Maps, code execution, computer use, Vertex AI Search, RAG Engine, Web Grounding for Enterprise, Parallel and Exa. `Tool::Other` sends any other tool as JSON |
| Grounding metadata | `Candidate::grounding_metadata`, `GenerateContentResponse::grounding_metadata` | `:generateContent` | Web, retrieval, Maps and image sources with their segments and scores, read from each candidate. The response also carries the first one |
| Embeddings | `EmbeddingRequest`, `EmbedContentRequest`, `VertexClient::embed`, `VertexClient::embed_content` | `:predict` or `:embedContent` | Sends the task type. Embedding 2 accepts text and media together. `embed` sends one Embedding 2 request per text instance |
| Token counting | `count_request_tokens`, `CountTokensRequest`, `count_tokens`, `count_text_tokens`, `compute_tokens` | `:countTokens`, `:computeTokens` | `count_request_tokens` includes the system instruction, tools and generation configuration, but not cached content. `compute_tokens` returns the tokens of a text. `claude_count_tokens` counts Claude requests |
| Chat helpers | `ChatMessage`, `ChatConversation`, `chat_impl`, `chat_with_context`, `stream_chat` | Generation endpoints | Text conversation helpers. System messages go into the system instruction. The history keeps only text, not thought signatures or other parts; keep your own `Content` list for those |
| Context caching | `CachedContent`, `CacheApi`, `VertexClient::cache` | `cachedContents` resources | Create, get, list, update and delete. A cache needs a model and is created in the location that serves it. Methods take full names or IDs, and `list_caches_in` lists another location, and `list_caches_for_model` the place of a model's caches |
| Model information | `ModelsApi`, `ModelDescriptor`, `ModelInfo` | Publisher model and project location resources | Service listing and lookup with version, launch stage, state and actions, plus built-in tables |
| Claude on Vertex | `claude::MessageRequest`, `claude_message`, `claude_stream` | `:rawPredict` and `:streamRawPredict` | Hosted messages and SSE, including adaptive thinking effort, multi-region endpoints, citations and detailed usage. Unknown blocks and events are kept as JSON. Blocks and tools take cache settings and any other field; `claude_count_tokens` counts a request |
| Gemini Live | `connect_live`, `LiveSession` | `BidiGenerateContent` WebSocket | Send and receive Vertex Live JSON messages |
| Interactions | `create_interaction`, `create_interaction_stream`, `stream_interaction`, `get_interaction`, `cancel_interaction`, `delete_interaction` | `interactions` | JSON calls, for example for Gemini Omni and Lyria 3. A broken stream can continue after the last event received |
| Managed Gemma | `chat_completions`, `stream_chat_completions` | `endpoints/openapi/chat/completions` | Global endpoint with OpenAI-compatible JSON and SSE |
| Publisher predictions | `predict`, `predict_long_running`, `fetch_predict_operation` | `:predict`, `:predictLongRunning`, `:fetchPredictOperation` | Model-specific JSON for Veo, Lyria 2, and Virtual Try-On |
| Batch prediction jobs | `batch_jobs()` with `create`, `create_in`, `get`, `list`, `list_in`, `cancel`, `delete` | v1 `batchPredictionJobs` | Gemini, Claude and tuned models, with Cloud Storage, BigQuery or multimodal datasets. Claude batches need a single region. A create is sent once |
| Tuning jobs | `tuning_jobs()` with `create`, `create_in`, `get`, `list`, `list_in`, `cancel` | v1 `tuningJobs` | Supervised and preference tuning, from a base or tuned model. A create is sent once |
| Tuned models | Any generation call with `projects/*/locations/*/endpoints/*` as the model | `endpoints` | Runs in the project and location of the endpoint. Also for caches and token counting |
| Publisher model configuration | `publisher_model_config`, `set_publisher_model_config` | v1beta1 `:fetchPublisherModelConfig`, `:setPublisherModelConfig` | Data sharing with the provider, request logging, inference event logging and Claude features. A change is sent once |
| Media request helpers | `media`, inline/file data types | Generation endpoints | MIME classification and typed multimodal request parts |
| Command-line applications | `vertex`, `vertex-chat`, `vertex-test` | Multiple | Available with the `cli` Cargo feature |

The implementation lives primarily in [`src/client.rs`](../src/client.rs),
[`src/api/`](../src/api/), [`src/cache.rs`](../src/cache.rs), and
[`src/claude/`](../src/claude/). Public re-exports are defined in
[`src/lib.rs`](../src/lib.rs).

## Model identifiers and discovery

`ModelDescriptor::parse` accepts these forms:

- A short model ID, with Google inferred unless the name resembles a Claude
  family name.
- `models/{model}`.
- `{publisher}/{model}` or `{publisher}:{model}`.
- `publishers/{publisher}/models/{model}`.
- A full
  `projects/{project}/locations/{location}/publishers/{publisher}/models/{model}`
  resource path.
- `projects/{project}/locations/{location}/endpoints/{endpoint}`, the endpoint of
  a tuned model.

Publisher inference is a convenience, not validation against a live provider
catalog. Use an explicit publisher path when inference would be ambiguous.
A full resource path keeps its project and location, whatever the client is
configured with. For any other form, the client takes them from its configuration
and model-specific routing.

`ModelsApi::list_models`, `list_models_for_publisher`, `get_model`, and
`list_locations` make service-backed requests. By contrast,
`ModelsApi::get_gemini_models` returns a built-in snapshot from the crate and
must not be treated as current service discovery.

Vertex does not report generation methods, display names or token limits, so
these are empty in listed models. `Model::supports_method` and
`get_models_with_features` use the snapshot instead. `false` there can also mean
that the snapshot does not know the model. `gemini-decision-2` is in the
snapshot, but the SDK has no call for its `decisions` method.

When you build requests or replies with struct literals, end them with
`..Default::default()`, or `..GenerationConfig::model_defaults()` for
`GenerationConfig`. New fields then do not break your code. `FunctionCall`,
`FunctionResponse` and `FunctionDeclaration` have no `Default`; set all of their
fields. Use `Part` accessors when reading text, media, and tool calls so signed and
annotated parts are handled alongside plain parts.

## Known limitations

- **Streams:** The buffer for one server-sent event has no size limit. A stream
  that closes early ends without an error, so check for a finish reason, or for
  `StreamEvent::MessageStop` with Claude.
- **Finish reasons:** A reason that the SDK does not know becomes
  `FinishReason::Unknown` and loses its name.
- **Embeddings:** Except for Embedding 2, `embed` puts all instances into one
  `:predict` call without checking how many the model accepts.
- **Thinking budgets:** `ThinkingConfig::with_budget` limits the value to 0 to
  32,768 tokens for every model.
- **Function calling:** `execute_function_calling_flow` makes one follow-up
  request. `FunctionDeclaration` has no field for a JSON Schema besides
  `parameters`, and partial arguments and multimodal function results have no
  typed fields.
- **Model listing:** There are no list filters or views. Only
  `get_models_with_features` follows page tokens for you.
- **Claude output:** `claude::OutputConfig` cannot hold an effort without a format.
  Set the effort with `claude::ThinkingConfig::adaptive`.
- **Claude token counting:** `claude_count_tokens` does not check for tools and
  sources that the endpoint refuses.
- **Sign-in:** A cached token that the service rejects is used until it expires.

## Scope boundaries

The following Vertex AI product areas do not currently have first-class client
operations in this crate:

| Area | Current status |
| --- | --- |
| Reading and writing the files of batch jobs | Not implemented; use a Cloud Storage or BigQuery client |
| Tuning that only v1beta1 has, training, and pipelines | Not implemented. This covers reinforcement tuning, distillation, full fine-tuning and tuning of partner models |
| Endpoint deployment and custom model serving | Not implemented |
| Vector Search, RAG Engine, and evaluation services | No calls to manage them. `Tool::retrieval` can search an existing RAG corpus or Vertex AI Search data store |
| API-key authentication | Not implemented; the client sends OAuth bearer tokens |
| Synchronous SDK facade | Not implemented; public network operations are async even when the `blocking` feature is enabled |

Vertex Cloud API keys/express mode and Gemini Developer API keys are distinct
surfaces. Developer API Files operations are not implied by Vertex multimodal
parts. Claude direct-API features that Vertex does not offer, such as Files, Message
Batches and the Admin API, are not missing Vertex operations.

Open a focused [feature request](https://github.com/ThreatFlux/vertex_rust_sdk/issues/new?template=feature_request.yml)
when a missing operation belongs in this SDK. Include the provider endpoint,
request/response shape, intended error behavior, and a test strategy.
