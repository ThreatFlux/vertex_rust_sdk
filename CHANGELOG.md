# Changelog

All notable changes to `threatflux-vertex-rust-sdk` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Some versions have no section here. To see what changed in one of them, compare its tag with
the one before, for example
[0.10.5 with 0.11.0](https://github.com/ThreatFlux/vertex_rust_sdk/compare/v0.10.5...v0.11.0).
The [releases page](https://github.com/ThreatFlux/vertex_rust_sdk/releases) lists all versions from
0.4.0 on.

## [Unreleased]

## [2.0.1] - 2027-01-01

### Fixed

- `vertex-chat` sends messages that only start with `temp` to the model, such as
  "Temperature in Paris?". It read them as the temperature command. The command
  is `temp` or `temp` and a number.
- `vertex-chat` stops at the end of its input, such as Ctrl+D or the last line of a pipe.
  It printed its prompt again and again.

## [2.0.0] - 2027-01-01

This release brings the SDK up to the current Vertex AI API and changes its own API in
several places. The
[2.0 migration guide](https://github.com/ThreatFlux/vertex_rust_sdk/blob/v2.0.0/docs/2.0-migration.md)
shows how to update your code for each entry marked **Breaking**.

### Context caching

- **Breaking:** `CacheApi::create_cache` needs the model that the cache is for,
  because Vertex rejects a cache without one. Set it with
  `CachedContent::with_model`. The cache is created in the location that serves
  the model, so requests for that model can read it.
- **Breaking:** `CachedContent` and `CacheUsageMetadata` have new fields and
  implement `Default`; end struct literals with `..Default::default()`.
- Read cache resources as Vertex returns them, without the input-only contents.
- Cache methods accept full resource names as well as IDs, `list_caches_in`
  lists another location, `list_caches_for_model` lists the place where a
  model's caches go, also in another project, and page tokens are encoded.
- Send `updateMask=expireTime` when an update sets an expiry time.
- Expand a bare cache ID in a generation request to the full name that Vertex
  requires.
- Send `create_cache` once. A retry could leave a second cache that is billed.
- Add tool configuration and customer-managed encryption keys to caches.
- `vertex cache create` takes `--model` and `vertex cache list` takes
  `--location`.

### Grounding

- `Tool::google_search` and `with_google_search` send the current
  `googleSearch` tool instead of the deprecated `googleSearchRetrieval`.
  `Tool::google_search_with` sets excluded domains, phishing protection and
  search types.
- Read grounding metadata from the candidate, where Vertex puts it, and the
  nested sources, segments and scores inside it. With several candidates, the
  response's own accessors describe the first one, like `text()`. The existing accessors and the
  flat `uri`, `title`, `content` and `text` fields are filled from them.
- Deprecate `with_grounding`, `with_google_search_no_attribution` and
  `Tool::google_search_with_config`. Vertex has no attribution option, so they
  now do the same as `with_google_search`.
- **Breaking:** `Tool` is non-exhaustive, and `Candidate`, `GroundingMetadata`,
  `GroundingChunk` and `GroundingSupport` have new fields and implement
  `Default`.

### Model routing and catalog

- **Breaking:** Claude models use the `global` location unless you configure
  another one. `DEFAULT_ANTHROPIC_LOCATION` changes from `us-east5` to `global`,
  and `Config` no longer inserts it into `publisher_locations`. Before, a Claude
  model that the SDK did not know went to a region that does not serve it.
- **Breaking:** a location that you configure for Claude always counts. The SDK
  used to send most Claude models to `global` even when you named `us-east5`,
  which now fails for models that this region does not serve. Configurations that
  an earlier release wrote to a file hold that value.
- **Breaking:** a full model name, `projects/*/locations/*/publishers/*/models/*`,
  keeps its project and location. They used to be replaced by those of the client
  without notice, so a request or a cache could go to another place.
- A location that code sets in a `Config` wins over `VERTEX_ANTHROPIC_LOCATION`,
  publisher names ignore case, and interactions use the location that
  `publisher_locations` sets for `google`.
- Refuse locations and model names that would change the host or path of a
  request. A region such as `evil.example/` used to receive the access token.
- Send Gemini generation models that the SDK does not know to `global`, except
  Gemini 2.5 and older, live and embedding models.
- Add Gemini 4 Hydrogen and Neon, Gemini Helium, Gemini Nano Banana 3, Gemini
  Decision 2, Gemini Robotics ER 2 Streaming, Claude Opus 5.6 and Claude Sonnet
  5.6 to the model catalog.
- `ModelInfo::retirement_date` returns the announced shutdown date.
- Leave the sampling options out for Gemini 3.5 Flash-Lite, Gemini Helium and
  Gemini Nano Banana 3, which refuse or ignore them, also when you set them.
- Examples, API samples and `vertex-test` use the SDK's default model instead of
  `gemini-2.0-flash-001` and `gemini-2.5-flash`, which are shut down.
  `vertex-test test-gemini2-flash` is now `test-default-model`; the old name
  still works.

### Claude replies

- A content block, stop reason, search error code or stream event that the SDK
  does not know no longer fails the whole reply. It is kept in an `Other`
  variant, and so is a block with a field that its variant has no place for.
  `ContentBlock::typed` gives the variant of such a block without the field.
  `redacted_thinking` blocks, the `schema_enforcement_failed` stop
  reason and the newer search error codes have their own variants.
- Read citations of documents and search results, also from streams through
  `ContentBlockDelta::citation`.
- `Usage` reports cache writes by lifetime, thinking tokens, server tool requests,
  the service tier and the speed.
- **Breaking:** `ContentBlock`, `StopReason`, `WebSearchErrorCode` and
  `StreamEvent` are non-exhaustive. `Citation`, `ContentBlockDelta` and `Usage`
  have new fields and implement `Default`.

### Claude requests

- `claude_count_tokens` counts the input tokens of a request.
- Content blocks and tools take their own `with_cache_control`, and
  `CacheControl::ephemeral_1h` keeps a cache for an hour. `system_blocks` sets
  the system prompt as blocks, so that part of it can be cached.
- Documents can come from plain text or text blocks, and take a title, context
  and a citation setting. `ContentBlock::tool_result_blocks` answers a tool call
  with text, images and documents.
- `RequestTool` has the bash, text editor and memory tools and the computer and
  browser toolsets. `RequestTool::Other` sends any other tool, and `with_field`
  sets any other option of a tool or block.
- `fast_mode` asks for faster output.
- `enable_citations` sets the option on each document. It set a field of the
  request, which Claude does not have.
- **Breaking:** `MessageRequest::system` is a `SystemPrompt`, which holds text or
  blocks.
- **Breaking:** `RequestTool` is non-exhaustive, and `CacheControl` has a `ttl`
  and implements `Default`.

### Gemini replies

- A content part, code language or code outcome that the SDK does not know no
  longer fails the whole reply. `Part` has variants for `toolCall` and
  `toolResponse`, and keeps anything else in `Part::Other`. Code results without
  output are read.
- Recognize the finish reasons `BLOCKLIST`, `PROHIBITED_CONTENT`, `SPII`,
  `MALFORMED_FUNCTION_CALL`, `NO_IMAGE` and `IMAGE_PROHIBITED_CONTENT`, which the
  SDK looked for under other names, and add seven newer ones.
- `text()` joins all text parts of the first candidate instead of returning only
  the first one.
- `UsageMetadata` reports thinking, cached and tool tokens, and tokens by
  modality.
- `block_reason()` and `is_blocked()` tell why Vertex refused a prompt, which
  used to look like an empty answer. Replies also keep the model version,
  response ID, creation time, finish message, quoted sources, pages read, log
  probabilities and safety scores.
- **Breaking:** `UsageMetadata`, `SafetyRating`, `GenerateContentResponse` and
  `StreamingResponse` have new fields and implement `Default`.
- **Breaking:** `Part`, `FinishReason`, `Language` and `Outcome` are
  non-exhaustive. `ExecutableCode` and `CodeExecutionResult` have an `id` and
  implement `Default`.
- Keep fields and annotations of a part that the SDK does not know. A thought
  that has one is not read as answer text, and every part of a reply goes back
  to Vertex unchanged. Such a part is `Part::Annotated`, so read parts with
  accessors. New ones are `as_function_response`, `as_file_data`,
  `as_executable_code`, `as_code_execution_result`, `as_tool_call` and
  `as_tool_response`.

### Streaming

- Characters that a network chunk splits are no longer garbled.
- Events can end with LF, CRLF or CR, also mixed and split between chunks.
- Events that follow a comment or an empty event at the end of a stream are no
  longer lost.
- A stream that starts with a byte order mark no longer panics in Interactions and
  chat completions. All streams use the SDK's own decoder, and
  `eventsource-stream` is gone (RUSTSEC-2026-0733).
- A chunk with many short lines is read in one pass, without moving the rest of it
  for each line.
- Text in a stream that is not valid UTF-8 is an error instead of replacement
  characters.
- **Breaking:** `streaming_support::SseStreamState` has no `buffer` field.
- A chunk that cannot be parsed is no longer written to the log in full.
- An error that Vertex sends inside a Gemini stream keeps its status and message.

### New Gemini request features

- Add the URL context, Google Maps, computer use, Vertex AI Search, RAG Engine,
  Web Grounding for Enterprise, Parallel and Exa tools. `Tool::Other` sends any
  other tool as JSON. A tool that is read from JSON with an option that the SDK
  does not know is kept there too.
- `generate_with_functions` refuses an empty or malformed tool before it sends
  the request.
- `ToolConfig` sets the user's location and language, and asks for the calls and
  outputs of tools that Google runs.
- Add the `XHIGH` thinking level, also as `--thinking-level xhigh` in the CLI.
- `GenerationConfig` has fields for the response format, media resolution, seed,
  penalties, log probabilities, routing and audio timestamps, and the `VIDEO`
  modality. `GenerateContentRequest` has fields for labels, Model Armor and media
  output. `with_extra` on both sends any field that the SDK does not know.
- `Part` can carry a video section and frame rate, a media resolution, a video
  processing strategy, an image role, document pages, spreadsheet cells and an
  audio section.
- **Breaking:** `ThinkingLevel` and `ResponseModality` are non-exhaustive.
  `GenerationConfig` and `GenerateContentRequest` have new fields; end struct
  literals with `..GenerationConfig::model_defaults()` or `..Default::default()`.
- **Breaking:** `ToolConfig::function_calling_config` is optional. Wrap it in
  `Some`, or use `ToolConfig::with_config`.

### Token counting

- `count_request_tokens` counts a whole generation request. `CountTokensRequest`
  has fields for the system instruction, tools and generation configuration, and
  the response reports billable characters and tokens by modality.
- `compute_tokens` lists the tokens of a text.
- **Breaking:** `CountTokensRequest` and `CountTokensResponse` have new fields
  and implement `Default`.

### Other fixes

- `Config::api_version` and `VERTEX_API_VERSION` take effect for content generation
  and token counting.
- A failed `:predict` embedding request returns the error of Vertex.
- Authentication errors give the reason, not only the step that failed.
- The user agent names the version of the SDK instead of `0.1.0`.
- Chat helpers send system messages as the system instruction. They put them
  among the contents, where Vertex only accepts the user and the model.
  `ChatConversation::to_request` builds the request.
- Embedding requests to `:predict` send `task_type`. They sent `taskType`, which
  Vertex ignores there, so vectors were not made for the chosen task. Add the
  `CODE_RETRIEVAL_QUERY` task. **Breaking:** `EmbeddingTaskType` is
  non-exhaustive.
- Debug output of `Tool::Other`, `RetrievalTool::external_api`, the
  `custom_configs` of Exa and Parallel, and fields set with `with_extra` or
  `with_param` shows only field names, because they can hold a credential.
- `vertex-test test-default-model` prints an answer that has a thought signature.
  It printed nothing for one.
- `vertex code-exec` names every part that has a thought signature in its
  summary, not as "Other part type".
- Requests write each field once. A value from `with_extra` or `with_param`
  replaces the typed setting of the same name, where both were written before.
  The follow-up of a function call, cache names, rules of a model and token
  counts go by that value too.

### Model discovery

- `Model` keeps the version, launch stage, state, category and actions that Vertex
  reports.
- `get_models_with_features` reads every page and falls back to the SDK's catalog,
  because Vertex does not report generation methods. It used to return nothing.
- Page tokens are encoded.
- **Breaking:** `Model` has new fields and implements `Default`.

### Batch and tuning jobs

- `batch_jobs` creates, reads, lists, cancels and deletes batch prediction jobs
  for Gemini, Claude and tuned models, with Cloud Storage, BigQuery or multimodal
  datasets.
- `tuning_jobs` creates, reads, lists and cancels supervised and preference tuning
  jobs, from a base model or a tuned one.
- A tuned model can be called by the name of its endpoint,
  `projects/*/locations/*/endpoints/*`, for generation, token counting and caches.
  The name of its registry entry is refused, because it cannot be called.

### Publisher model configuration

- `publisher_model_config` and `set_publisher_model_config` read and set a
  project's configuration of a publisher model: data sharing with the provider,
  logging of requests and replies to BigQuery, inference event logging, and
  Claude features. Some Claude models refuse requests until data sharing is on.
  It sends your data to the provider, so the SDK never turns it on by itself.

### Interactions

- `create_interaction_stream` streams a new interaction, `stream_interaction`
  streams an existing one and can continue after the last event received,
  `cancel_interaction` stops one that runs in the background, and
  `delete_interaction` deletes a stored one.

### Sign-in

- `GOOGLE_APPLICATION_CREDENTIALS` takes user, impersonated and federated
  credential files as well as service account keys. `CredentialFileAuth` reads
  them directly. Federation needs a subject token from a file or a URL.
- **Breaking:** `ApplicationDefaultCredentials` uses the file that
  `gcloud auth application-default login` writes before it asks the gcloud CLI
  for a token, as other Google Cloud clients do. The two can be signed in with
  different accounts, so a file that does not work is an error.
- Concurrent calls share one token renewal, also of a short-lived token, and a
  token that is still valid outlives a failed one. A reply with an empty or expired
  token counts as failed. Sign-in requests time out after 30 seconds, follow no
  redirects and use no proxy.
- A gcloud CLI that is signed in but fails is an error, instead of a silent
  switch to the account of the metadata service.
- Errors of a failed sign-in, which can end up in logs, give the HTTP status and a
  standard error code, and no longer the whole reply.
- Refuse credentials for another cloud (`universe_domain`).
- **Breaking:** a service account key whose `token_uri` does not use HTTPS is
  refused, except on the local machine.
- `CredentialFileAuth` and `ApplicationDefaultCredentials` name the quota project
  of the file, or `GOOGLE_CLOUD_QUOTA_PROJECT`, in `x-goog-user-project`. A
  custom provider can return one from the new `AuthProvider::quota_project`.

## [1.0.3] - 2026-12-29

The SDK API and behavior are unchanged from 1.0.2.

### Changed

- Updated the development toolchain and the Docker builder to Rust 1.101.0, and
  the dependencies to their latest stable versions.

## [1.0.2] - 2026-12-26

The SDK API and behavior are unchanged from 1.0.1.

### Changed

- Updated the dependencies to their latest stable versions.

## [1.0.1] - 2026-12-11

The SDK API and behavior are unchanged from 1.0.0.

### Changed

- Updated the development toolchain to Rust 1.100.1, and the dependencies to their
  latest stable versions.

## [1.0.0] - 2026-11-18

### Changed

- **Breaking:** public cache and Claude response timestamps now use the SDK's
  re-exported Jiff `Timestamp`. JSON remains RFC3339; see the
  [maintained-time migration guide](docs/maintained-time-migration.md).
- Removed the unused `gcp_auth` declaration and its chrono dependency. Built-in
  environment, service-account and ADC authentication providers remain available.
- Reject out-of-range OAuth lifetimes before replacing cached tokens, and compute
  refresh margins without subtracting from the timestamp's minimum boundary.

- Consolidated dependency updates onto stable Rust 1.99.1, refreshed all
  resolvable Cargo dependencies, GitHub Actions pins, and both container base
  digests. The consumer MSRV remains Rust 1.96.0.
- Container SARIF reports include all severities so lower-severity findings
  remain visible during security review.

### Security

- Removed all reviewed vulnerable OS runtime components from container images:
  compile the CLI and tini statically against musl and use pinned
  distroless/static. Preserve all Cargo features, configure CA trust explicitly,
  and verify static linkage plus authentication/TLS/process behavior in CI on
  each published architecture. Dismissed the original ten evidence-backed false positives;
  retain the disputed zlib finding until replacement-image scans resolve it.
- Fixed the additional CA advisory affecting the original published image by
  importing maintained Debian trust data and its package provenance. Reject
  distrusted roots, pin Trivy, and require TLS 1.2 in HTTPS fixtures.
- Reviewed all 31 open container code-scanning alerts with individual
  applicability decisions, supporting evidence, and remediation plans in
  `docs/security/`. Vulnerable system packages without stable distribution
  fixes remain documented; the dependency refresh does not claim to fix them.

### Fixed

- `release.yml` writes the Windows archive's `.sha256` file with an LF line
  ending, like the Unix archives' files. Every `vertex-windows-amd64.zip.sha256`
  asset published so far (0.8.0 to 0.10.2) ends in CRLF, so `shasum -a 256 -c`
  and macOS `sha256sum -c` report the archive as missing; check one with
  `tr -d '\r' < vertex-windows-amd64.zip.sha256 | shasum -a 256 -c` (the hash
  itself is correct).

## [0.10.2] - 2026-10-06

Container images now ship for `linux/arm64` as well as `linux/amd64`. The SDK
API and behavior are unchanged from 0.10.1.

### Changed

- The Docker workflow publishes multi-platform images for `linux/amd64` and
  `linux/arm64`, matching rust-cicd-template. Images up to 0.10.1 were
  `linux/amd64` only. The `arm64` image is built under QEMU emulation, and
  before the image is signed the workflow checks that the pushed index holds
  every platform and runs each platform's CLI (`--version`, `--help`, and the
  non-root user check). Pull requests still build `linux/amd64` only. The
  `RUST_TEMPLATE_DOCKER_PLATFORMS` repository variable overrides the list.

### Security

- `release.yml` no longer has a `source_ref` dispatch input. Every job builds
  the commit the run started on: the pushed tag, or the branch or tag picked
  with `gh workflow run release.yml --ref <ref>`. A dispatch can no longer
  point the build, SBOM, and publish jobs at another revision, such as an
  unreviewed pull request head, while they run with the default branch's cache
  scope. To rebuild an existing tag, dispatch on that tag. Auto Release is
  unaffected: the App's tag push starts `release.yml` on the tag, and the
  `GITHUB_TOKEN` fallback dispatches on the tag without the input.

## [0.10.1] - 2026-10-06

A maintenance release covering the toolchain, dependencies, container image,
and release automation. The SDK API and behavior are unchanged from 0.10.0.

### Changed

- Updated the development toolchain and Docker builder to stable Rust 1.99.0,
  retaining the Rust 1.96.0 consumer MSRV and existing Cargo features.
- The Docker image builds on `rust:1.99.0-trixie` and runs on distroless
  `gcr.io/distroless/cc-debian13:nonroot`, both pinned by digest. The runtime
  has no shell or package manager and runs as uid/gid 65532 in `/data`. Its
  entrypoint is now the CLI itself, so arguments go straight to it
  (`docker run <image> --help`); `/usr/local/bin/vertex` links to the binary.
- Refreshed stable dependencies, transitive security fixes, immutable GitHub
  Actions pins, and development tool versions.
- Added worktree-aware repository hooks and a local gate matching hosted
  Clippy, feature powerset, MSRV, documentation, benchmark, and security checks.
- Removed the stale RSA advisory exemption; RSA is absent from the dependency
  graph.
- The release workflow resolves its source ref to one commit and builds,
  generates SBOMs for, and publishes that exact commit, matching the release
  tag even if a source branch moves mid-release. It refuses to run when the
  release tag already exists on a different commit or does not point to a
  commit. It creates a missing tag through the API and checks the tag on
  GitHub before publishing, so a concurrent run cannot publish under another
  commit's tag.
- Manual `release.yml` dispatches accept `dry_run`, which builds and packages
  every target, generates SBOMs, runs `cargo publish --dry-run`, and builds the
  Docker image without creating a tag or GitHub Release, uploading assets,
  publishing to crates.io, or pushing an image. A real release stops before
  tagging when the requested version differs from the `Cargo.toml` version; a
  dry run only warns. Manual `auto-release.yml` dispatches accept `dry_run` to
  report the next release without committing, tagging, or releasing.
- Releases publish to crates.io through trusted publishing: the publish job
  runs in the `crates-io` environment and exchanges its GitHub OIDC identity
  for a short-lived token instead of reading a registry token secret. A failed
  publish fails the release, and a version already on crates.io is skipped.
  The release workflow token is read-only except in the jobs that create the
  tag and release or upload assets.
- Automatic releases are cut with the organization's GitHub App token through
  `github_actions` v0.7.7. The App's release tag starts `release.yml` and
  `docker.yml` through their tag triggers instead of an explicit dispatch, so
  neither runs twice for one tag. Its release commit on `main` now also gets a
  branch Docker run, so the `main` and `latest` images follow the release.
  Docker push runs for the same commit wait for each other, so neither
  overwrites the short-SHA image tag the other is scanning.

### Added

- A current Vertex AI feature audit and staged implementation plan. The audit
  documents existing behavior and gaps; it does not add new provider features.

### Security

- The Docker runtime image moves off Debian 12 (bookworm), whose packages
  carried open Trivy findings with no Debian 12 fix, to distroless Debian 13
  (trixie). The CLI binary and SBOM are root-owned and read-only to the runtime
  user.

## [0.10.0] - 2026-08-12

These changes shipped as 0.10.0. The manifest was set to 0.9.0, but the
automated release bumped the minor version again for the `feat` commit, so
0.9.0 was never tagged or published.

### Added

- Gemini 3.1 Pro, Flash, and Flash Lite model metadata and aliases in `model_info.rs`.
- `gemini-embedding-001` model metadata for the Vertex text embeddings API.
- `EmbeddingsApi` module (`src/api/embeddings.rs`) wrapping the Vertex predict endpoint with
  request/response types, batch support, task types, and output dimensionality control.
- Public re-exports for all embedding types from the crate root.
- Gap analysis document (`docs/gap_analysis_mar_2026.md`) tracking Vertex AI coverage.
- Claude Opus 4.6 and Sonnet 4.6 model metadata (1M context, 128K/64K output, bare IDs).
- Claude Opus 4.1, Sonnet 4, and Opus 4 model metadata with version overrides.
- Adaptive thinking support (`ThinkingConfig::adaptive()`) with effort levels for Claude 4.6+.
- Thinking display omission (`with_display_omitted()`) for faster streaming.
- Structured output support (`OutputConfig` with JSON schema) for Claude 4.5+.
- Citations configuration (`CitationsConfig`, `enable_citations()`) for document content.
- `ContentBlock::Thinking` variant for extended thinking response blocks.
- `StopReason::ModelContextWindowExceeded` variant.
- `WebSearchToolType::WebSearchV2` and `WebSearchTool::new_v2()` for 4.6 models with dynamic
  filtering.
- `ToolChoice::None` variant to disable tool use.
- Thinking delta support in `ContentBlockDelta` for streaming.
- `Usage.cache_creation_input_tokens: Option<u32>` and `Usage.cache_read_input_tokens: Option<u32>`
  for Anthropic prompt-cache accounting on Vertex Claude responses.
- `ContentBlockDelta.signature: Option<String>` field carrying the cryptographic signature chunks
  emitted after extended-thinking text during SSE streaming.

### Changed

- Updated all README examples from retired `gemini-2.0-flash-001` to `gemini-2.5-flash`.
- Refreshed Supported Models section in README with full model lineup including Claude variants.
- Registered Gemini 3.1 models as global-location models in client routing.
- Claude 4.6 models use bare IDs (no `@date` suffix) in version override logic.
- Claude 4.1/4.0 models get appropriate `@date` version suffixes.
- All new Claude model families route through global location.
- Web search beta header auto-detection distinguishes v1 and v2 tool variants.

## [0.7.0] - 2026-08-10

### Added

- Claude 5 model support for Vertex: model metadata and aliases in `model_info.rs`, descriptor entries in
  `model_descriptor.rs`, and Claude 5 coverage in the `vertex_test` binary configuration.

### Changed

- Client routing recognizes the Claude 5 model family.
- Overhauled the Vertex SDK onboarding documentation.

## [0.4.0] - 2026-03-23

### Changed

- Extracted the SDK from `ThreatFlux/core` into a standalone repository with dedicated CI, release, and security
  automation.
- Updated crate metadata and repository references for standalone publishing.

### Fixed

- Switched RSA key generation to `rsa::rand_core::OsRng` for compatibility with the current RSA crate stack.

## [0.3.2] - 2025-12-01

### Added

- Initial tracked release within `ThreatFlux/core`.
