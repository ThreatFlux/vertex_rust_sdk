# ThreatFlux Vertex Rust SDK

[![Crates.io](https://img.shields.io/crates/v/threatflux-vertex-rust-sdk.svg)](https://crates.io/crates/threatflux-vertex-rust-sdk)
[![Documentation](https://docs.rs/threatflux-vertex-rust-sdk/badge.svg)](https://docs.rs/threatflux-vertex-rust-sdk)
[![MSRV](https://img.shields.io/badge/MSRV-1.96.0-orange.svg)](Cargo.toml)
[![CI](https://github.com/ThreatFlux/vertex_rust_sdk/actions/workflows/ci.yml/badge.svg)](https://github.com/ThreatFlux/vertex_rust_sdk/actions/workflows/ci.yml)
[![Security](https://github.com/ThreatFlux/vertex_rust_sdk/actions/workflows/security.yml/badge.svg)](https://github.com/ThreatFlux/vertex_rust_sdk/actions/workflows/security.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

An async Rust client for generative AI APIs on Google Cloud Vertex AI. The
crate provides Gemini content generation, streaming, tools, embeddings, token
counting, chat helpers, context caching, Claude on Vertex, and optional command
line applications.

> [!IMPORTANT]
> This is a community-maintained ThreatFlux project. It is not an official
> Google, Google Cloud, Vertex AI, Gemini, Anthropic, or Claude SDK.

A release that breaks the public API gets a new major version. 2.0 is one: read
the [2.0 migration guide](docs/2.0-migration.md) before you upgrade from 1.x, and
the [changelog](CHANGELOG.md) for every change.

## Table of contents

- [Why this SDK?](#why-this-sdk)
- [New in 2.0](#new-in-20)
- [Quick start](#quick-start)
- [API coverage](#api-coverage)
- [Current models](#current-models)
- [Common examples](#common-examples)
- [Cargo features](#cargo-features)
- [Configuration and reliability](#configuration-and-reliability)
- [Command-line applications](#command-line-applications)
- [Container runtime](#container-runtime)
- [Documentation](#documentation)
- [Development](#development)
- [Support and security](#support-and-security)
- [License](#license)

## Why this SDK?

- One `VertexClient` for Google and Anthropic publisher model paths.
- Typed request, response, streaming, tool, safety, grounding, and cache data.
- Configurable timeouts and bounded retries for selected HTTP status codes.
- Explicit authentication providers for workload, service-account, and custom
  credential strategies.
- Three optional CLIs plus focused, runnable examples.
- Rust 1.96.0 minimum supported Rust version (MSRV), enforced in CI.

See the [API coverage guide](docs/api-coverage.md) for implemented operations
and known scope boundaries.

## New in 2.0

- Requests: more built-in tools (URL context, Google Maps, computer use, Vertex AI
  Search, RAG Engine and further web searches), response formats, seed, penalties,
  log probabilities, labels, Model Armor and options on media parts. `with_extra`
  and `Tool::Other` send what the SDK has no field for.
- Replies: block reasons, thinking and cached token counts, response IDs, quoted
  sources, and grounding sources on each candidate. An unknown kind of part,
  block or event no longer fails the reply.
- Context caching: caches name their model and are created where it is served.
- Token counting: `count_request_tokens` counts a whole request, and
  `compute_tokens` lists the tokens of a text.
- Interactions: stream, resume, cancel and delete.
- Sign-in: user, service account, impersonated and federated credential files,
  gcloud's application default credentials, and quota projects.
- Models: Claude runs in `global` by default, and
  `ModelInfo::retirement_date` gives announced shutdown dates.
- Batch prediction jobs, and supervised, preference and continuous tuning jobs. A
  tuned model is called by the name of its endpoint.
- Claude: token counting, cache settings for single blocks and tools, citations
  and options on documents, images in tool results, and the bash, text editor,
  memory, computer and browser tools.
- Publisher models: read and set data sharing and logging for a project.

## Quick start

### Requirements

- Rust 1.96.0 or newer.
- A Google Cloud project with the Vertex AI API enabled and suitable IAM
  permissions.
- A model available to that project in the selected location. Model IDs and
  regional availability are controlled by the provider and can change
  independently of this crate.
- One of the authentication sources described in the
  [configuration guide](docs/configuration.md#authentication).

For a library-only application, add the latest published crate without its
default CLI features:

```bash
cargo add threatflux-vertex-rust-sdk --no-default-features
cargo add tokio --features macros,rt-multi-thread
```

These commands let Cargo record the current compatible releases in your
application's manifest and lockfile instead of duplicating a version number
that can become stale in this README.

Configure a project, location, and model. On a development machine, the gcloud
CLI can provide the credentials:

```bash
gcloud auth login
gcloud auth print-access-token >/dev/null

export VERTEX_PROJECT_ID="your-project-id"
export VERTEX_REGION="us-central1"
export VERTEX_MODEL="a-model-available-in-that-location"
```

If this machine also has gcloud's application default credentials, the SDK uses
those before the account of the gcloud CLI. Elsewhere, set
`GOOGLE_APPLICATION_CREDENTIALS` to a credential file of any supported type. See
the [sign-in order](docs/configuration.md#authentication).

In that application, save the following complete program as `src/main.rs`.
The code is kept identical to [`examples/quickstart.rs`](examples/quickstart.rs)
and compiled in the documentation workflow.

<!-- BEGIN QUICKSTART -->
```rust
use threatflux_vertex_rust_sdk::{config::Config, GenerateContentRequest, VertexClient};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    let model = config.model.clone();
    let client = VertexClient::new(config).await?;

    let request = GenerateContentRequest::new("Explain why observability matters.");
    let response = client.generate_content(&model, &request).await?;

    if let Some(text) = response.text() {
        println!("{text}");
    }

    Ok(())
}
```
<!-- END QUICKSTART -->

Run the consumer application with:

```bash
cargo run
```

From a clone of this repository, run the synchronized example with:

```bash
cargo run --example quickstart --no-default-features
```

Client construction validates the configuration and reads a credential file if
there is one. It fetches the first token on the first API request. See
[authentication and configuration](docs/configuration.md)
before deploying to production.

## API coverage

| Area | Primary surface | Status |
| --- | --- | --- |
| Content generation | `VertexClient::generate_content` | Implemented |
| Server-sent event streaming | `VertexClient::stream_generate_content` | Implemented |
| Built-in tools | `Tool`, `GenerateContentRequest::with_tool` | Implemented |
| Tools and function calling | `GenerateContentRequest`, `FunctionBuilder`, `execute_function_calling_flow` | Implemented |
| Structured output, grounding, safety, and thinking request types | `types` module | Implemented |
| Text and multimodal embeddings | `VertexClient::embed`, `VertexClient::embed_content` | Implemented |
| Token counting | `VertexClient::count_request_tokens`, `count_tokens`, `count_text_tokens`, `compute_tokens` | Implemented for Gemini |
| Multi-turn chat helpers | `ChatConversation`, `chat_with_context`, `stream_chat` | Implemented |
| Context caching | `VertexClient::cache` | Implemented |
| Models and locations | `VertexClient::models` | Implemented; see discovery caveat below |
| Claude on Vertex | `claude_message`, `claude_stream`, `claude_count_tokens` | Implemented |
| Publisher model configuration | `publisher_model_config`, `set_publisher_model_config` | Data sharing and logging settings of a project |
| Batch prediction jobs | `VertexClient::batch_jobs` | Create, read, list, cancel and delete |
| Tuning jobs | `VertexClient::tuning_jobs` | Supervised and preference tuning, also of a tuned model |
| Gemini Live | `VertexClient::connect_live`, `LiveSession` | Bidirectional WebSocket with JSON messages |
| Interactions (Gemini Omni, Lyria 3) | `create_interaction`, `create_interaction_stream`, `stream_interaction`, `get_interaction`, `cancel_interaction`, `delete_interaction` | JSON requests, with streaming and background results |
| Managed Gemma | `chat_completions`, `stream_chat_completions` | OpenAI-compatible JSON requests |
| Veo, Lyria 2, and Virtual Try-On | `predict`, `predict_long_running`, `fetch_predict_operation` | JSON prediction requests |
| Command-line applications | `vertex`, `vertex-chat`, `vertex-test` | Optional `cli` feature |

`ModelsApi::get_gemini_models` returns a built-in snapshot; it is not live
service discovery. Prefer service-backed listing methods when current project
availability matters. Vertex does not report generation methods, so
`get_models_with_features` takes those from the snapshot. Coverage describes SDK
code, not entitlement or model availability in a particular project or region.

The detailed [coverage matrix](docs/api-coverage.md) also lists known limitations
and Vertex AI product areas that the SDK does not support.

## Current models

`gemini-3.8-flash` is the default for general-purpose generation. Pass a model
ID explicitly to use a different Gemini or Claude release.

| Models | Example IDs | SDK entry point |
| --- | --- | --- |
| Gemini 4, Helium and Flash | `gemini-4-hydrogen`, `gemini-4-neon`, `gemini-4-carbon`, `gemini-4-argon`, `gemini-helium`, `gemini-3.8-flash`, `gemini-3.5-flash-lite` | `generate_content`, `stream_generate_content` |
| Gemini image and speech | `gemini-nano-banana-3`, `gemini-nano-banana-2.1`, `gemini-3.8-flash-tts`, `gemini-3.8-flash-lite-tts`, `gemini-3.5-transcribe` | `generate_content` with model-specific `GenerationConfig` |
| Gemini Live | `gemini-3.8-live`, `gemini-robotics-er-2-streaming-preview` | `connect_live` |
| Gemini Embedding 2 | `gemini-embedding-2` | `embed` for text, `embed_content` for multimodal input |
| Video and music | `gemini-omni-1.2-flash`, `lyria-3-pro-preview`, `veo-3.1-generate-001` | `create_interaction` or `create_interaction_stream` for Omni and Lyria 3, `predict_long_running` for Veo |
| Claude | `claude-opus-5-5`, `claude-sonnet-5-6`, `claude-haiku-5-5`, `claude-fable-5-2` | `claude_message`, `claude_stream` |
| Managed Gemma 4 | `google/gemma-4-26b-a4b-it-maas` | `chat_completions`, `stream_chat_completions` |

The SDK also recognizes allowlisted variants such as the Gemini 4 cyber models
and Claude Mythos 5. Check project access and supported regions before using
them. `get_model_info(id)` returns what the SDK knows about a model, including its
announced shutdown date from `ModelInfo::retirement_date`. See
[Google's model catalog](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/google-models)
and [Anthropic's Google Cloud model reference](https://platform.claude.com/docs/en/build-with-claude/claude-models-on-google-cloud/google-managed).

```bash
vertex generate --model gemini-4-argon --thinking-level medium "Explain DNS caching"
vertex-test generate --model claude-sonnet-5-6 --prompt "Explain DNS caching"
```

Add `--web-search` to `vertex-test generate` or `vertex-test stream` to request
Claude web search when your Google Cloud organization allows it. For Gemini 4,
Gemini Helium and Gemini 3.8 Flash, use `thinking_level` for reasoning control.
`xhigh` is for Gemini 4 Hydrogen and Neon and Gemini Helium.

The SDK leaves `temperature`, `top_p` and `top_k` out of requests to these models,
and to Gemini 3.7 Flash, 3.6 Flash, 3.5 Flash-Lite and Nano Banana 3. They use the
provider's sampling defaults, even when a request sets its own values.

## Common examples

Live examples are gated by the `examples` feature and require credentials,
project access, and a suitable model.

| Example | Demonstrates | Run command |
| --- | --- | --- |
| [`quickstart.rs`](examples/quickstart.rs) | Minimal environment-configured generation | `cargo run --example quickstart --no-default-features` |
| [`basic_generation.rs`](examples/basic_generation.rs) | Generation configuration and usage metadata | `cargo run --example basic_generation --features examples` |
| [`streaming/`](examples/streaming/) | Modular SSE streaming client | `cargo run --example streaming --features examples` |
| [`function_calling/`](examples/function_calling/) | Tool declarations and tool-result loop | `cargo run --example function_calling --features examples` |
| [`token_counting.rs`](examples/token_counting.rs) | Token counts for varied content | `cargo run --example token_counting --features examples` |
| [`chat.rs`](examples/chat.rs) | Interactive multi-turn chat | `cargo run --example chat --features examples` |
| [`context_caching/`](examples/context_caching/) | Cache lifecycle and reuse | `cargo run --example context_caching --features examples` |

Examples intentionally avoid promising a permanently available default model.
Check each example's environment variables before running it.

## Cargo features

| Feature | Default | Effect |
| --- | --- | --- |
| `default` | Yes | Enables `blocking` and `cli` |
| `blocking` | Yes | Forwards `reqwest/blocking`; the SDK's public request API remains async |
| `cli` | Yes | Builds `vertex`, `vertex-chat`, and `vertex-test` with their UI dependencies |
| `native-tls` | No | Adds reqwest's vendored native-TLS backend; does not disable rustls |
| `rustls-tls` | No | Compatibility feature forwarding `reqwest/rustls`; rustls is already enabled by the base dependency |
| `examples` | No | Enables the credentialed examples registered in `Cargo.toml` |
| `integration-tests` | No | Compiles the credentialed integration-test target |

For applications that only need the async library, prefer
`default-features = false`. Add `cli` only when installing or embedding the
command-line programs.

## Configuration and reliability

`Config::from_env()` recognizes project, location, model, timeout, retry,
publisher-location, API-version, debug, and base-URL settings. The
[configuration guide](docs/configuration.md) documents exact precedence,
authentication resolution, defaults, and security considerations.

Operational behavior worth knowing:

- The default request timeout is 60 seconds.
- `max_retries` defaults to three retries after the initial attempt.
- Retries apply to HTTP 429, 500, 502, 503, and 504 responses. Transport errors
  are returned immediately. Calls that start a job or change a resource are
  [sent only once](docs/configuration.md#timeouts-and-retries).
- Backoff honors numeric `Retry-After` seconds; otherwise it uses capped
  exponential delays without jitter.
- The HTTP client disables environment proxy discovery with `no_proxy()`.
- `VERTEX_BASE_URL` is intended for controlled test or proxy endpoints; never
  populate it from untrusted input.

The crate returns [`VertexError`](https://docs.rs/threatflux-vertex-rust-sdk/latest/threatflux_vertex_rust_sdk/error/enum.VertexError.html)
for authentication, configuration, HTTP, API, serialization, token, streaming,
and I/O failures. Callers should decide which application-level operations are
safe to retry; tool executions and other side effects may not be idempotent.

## Command-line applications

Install the optional binaries from crates.io:

```bash
cargo install --locked threatflux-vertex-rust-sdk --features cli
vertex --help
vertex-chat --help
vertex-test --help
```

Use runtime help as the authoritative command reference. [`CLI.md`](CLI.md)
is a longer guide to the interactive `vertex-chat` and covers the main commands
of the other two.

## Container runtime

Images of the `vertex` CLI for `linux/amd64` and `linux/arm64` are published to the
GitHub Container Registry, with a tag for each release:

```bash
docker run --rm ghcr.io/threatflux/vertex_rust_sdk:latest --help
```

They hold the CLI, built with all Cargo features as a fully static musl
executable, and a static tini init process. The pinned distroless/static
runtime includes CA certificates and the nonroot account, without glibc, zlib,
GCC shared libraries, a shell or a package manager. Native TLS retains vendored
OpenSSL, and `SSL_CERT_FILE` points to the shipped CA bundle. Standard musl
hostname resolution applies; glibc NSS plugins and gcloud are not provided.

After `make docker-build`, run `make docker-check` to verify static linkage and
exercise token/service-account authentication, trusted and rejected HTTPS,
hostname resolution, read-only execution and signal forwarding. These checks
also run in container CI for each published architecture. See
[SECURITY.md](SECURITY.md#container-images) for how the images are kept free of
vulnerable system packages.

## Documentation

- [API reference](https://docs.rs/threatflux-vertex-rust-sdk)
- [API coverage and boundaries](docs/api-coverage.md)
- [Authentication, configuration, retries, and security](docs/configuration.md)
- [Migrating to 2.0](docs/2.0-migration.md), and
  [timestamps from 0.x](docs/maintained-time-migration.md)
- [Command-line applications](CLI.md)
- [Contributing guide](CONTRIBUTING.md)
- [Security policy](SECURITY.md)
- [Changelog](CHANGELOG.md)

## Development

The repository pins Rust 1.101.0 for development. Consumers require Rust 1.96.0
or newer.

```bash
make dev-setup    # pinned development tools
make hooks-install # repository hooks, including linked worktrees
make ci-local    # hosted lint, tests, feature powerset, MSRV, docs, benchmarks, security
make ci-quick     # documentation contract, formatting, lint, and cargo check
make test         # all feature-enabled tests
make test-doc     # rustdoc examples
make docs         # rustdoc with warnings denied
```

`make docs-check` validates README feature/MSRV claims, release-safe install
guidance, the synchronized quickstart, and local documentation links. See
[CONTRIBUTING.md](CONTRIBUTING.md) for the complete workflow.

## Support and security

Use [GitHub issues](https://github.com/ThreatFlux/vertex_rust_sdk/issues) for
reproducible bugs and focused feature requests. Do not include access tokens,
service-account JSON, prompts containing sensitive data, or provider response
bodies that may contain private content.

Report vulnerabilities privately using the process in [SECURITY.md](SECURITY.md).

## License

Licensed under the [MIT License](LICENSE).
