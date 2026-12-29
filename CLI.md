# Vertex AI Chat CLI

Interactive command-line chat interface for testing the Vertex AI SDK. The
`vertex` and `vertex-test` programs are described
[at the end](#other-command-line-programs).

## Build

```bash
# Build the CLI with optional features
cargo build --bin vertex-chat --features cli

# Or build in release mode for better performance
cargo build --release --bin vertex-chat --features cli
```

## Requirements

### Authentication

The CLI uses the same authentication resolution as the library. For local
development, create application default credentials:

```bash
gcloud auth application-default login
```

Without them, the CLI uses the account that `gcloud auth login` set.

For a service account key or another credential file:

```bash
export GOOGLE_APPLICATION_CREDENTIALS="/path/to/credentials.json"
```

See the [authentication guide](docs/configuration.md#authentication) for the
exact order, the supported file types, quota projects, and secret-handling
cautions.

### Project Configuration

```bash
export VERTEX_PROJECT="your-gcp-project-id"
export VERTEX_LOCATION="us-central1"  # or your preferred region
```

## Usage

### Basic Usage

```bash
cargo run --bin vertex-chat --features cli -- --project your-project-id
```

### With All Options

```bash
cargo run --bin vertex-chat --features cli -- \
  --project your-project-id \
  --location us-central1 \
  --model gemini-3.8-flash \
  --temperature 0.9 \
  --max-tokens 8192 \
  --system "You are a helpful assistant"
```

### Using Environment Variables

If you've set `VERTEX_PROJECT` and `VERTEX_LOCATION`:

```bash
cargo run --bin vertex-chat --features cli
```

## Command-Line Options

```text
Options:
  -p, --project <PROJECT>           Project ID
  -l, --location <LOCATION>         Location/region [default: us-central1]
  -m, --model <MODEL>               Model to use [default: gemini-3.8-flash]
  -t, --temperature <TEMPERATURE>   Temperature (0.0 to 2.0) [default: 0.9]
  -o, --max-tokens <MAX_TOKENS>     Max output tokens [default: 8192]
  -s, --system <SYSTEM>             System instruction
  -d, --debug                       Enable debug logging
  -h, --help                        Print help
  -V, --version                     Print version
```

## Interactive Commands

While chatting, you can use these commands:

- `help` - Show available commands
- `clear` - Clear conversation history
- `stats` - Show conversation statistics
- `temp` - Change temperature setting
- `quit` / `exit` / `bye` - Exit the chat

## Examples

### Simple Chat

```text
$ cargo run --bin vertex-chat --features cli

=== Vertex AI Chat ===
Project: my-project
Location: us-central1
Model: gemini-3.8-flash
Temperature: 0.9

Commands: 'help', 'clear', 'stats', 'temp', 'quit'

You: Hello! What can you help me with?
Assistant: Hello! I'm an AI assistant powered by Google's Gemini model...

(tokens: 12 in, 85 out, 97 total)

You: quit
Goodbye!
```

### With System Instruction

````bash
cargo run --bin vertex-chat --features cli -- \
  --system "You are a Python expert. Always provide code examples."

You: How do I read a file in Python?
Assistant: Here's how to read a file in Python:

```python
# Read entire file
with open('file.txt', 'r') as f:
    content = f.read()
```...
````

### Adjusting Temperature

```text
You: temp
New temperature (0.0-2.0): 1.5
Temperature set to 1.5

You: Tell me a creative story
Assistant: Once upon a time in a digital realm...
```

The default model, `gemini-3.8-flash`, and other current Gemini models use the
provider's sampling defaults. For them, the SDK leaves the temperature out of the
request, so this setting has no effect.

## Token Usage

The CLI displays token usage after each response:

```text
(tokens: 45 in, 128 out, 173 total)
```

- **in**: Prompt tokens (your input + conversation history)
- **out**: Completion tokens (model's response)
- **total**: Total tokens consumed

## Troubleshooting

### Authentication Errors

```text
Error: Authentication failed: No credentials found. Set GOOGLE_ACCESS_TOKEN or
GOOGLE_APPLICATION_CREDENTIALS, or run gcloud auth application-default login.
```

**Solution**: Provide one of the credentials that the message names. A
credential file that cannot be loaded stops the CLI at the start instead.

### Project Not Found

```text
Error: Project ID required (--project or VERTEX_PROJECT)
```

**Solution**: Provide project ID via `--project` flag or `VERTEX_PROJECT` environment variable.

### Model Not Available

```text
Error: HTTP error: 404 - ...
```

**Solution**: Check that the model ID is enabled for the project and available
in the selected location. Model catalogs change independently of the CLI. Use
`vertex --project <PROJECT> models list` or your provider console to inspect
current project availability, then pass the chosen ID with `--model`.

### Rate Limiting

```text
Error: HTTP error: 429 - ...
```

**Solution**: Wait a moment before continuing. Consider reducing request frequency.

## Development

### Enable Debug Logging

```bash
cargo run --bin vertex-chat --features cli -- --debug
```

This enables debug-level output for events the CLI and SDK emit. The SDK does
not log every request, authentication step, or response body.

### Build for Distribution

```bash
# Build optimized binary
cargo build --release --bin vertex-chat --features cli

# Binary location
./target/release/vertex-chat --help
```

## Features

- Multi-turn conversation history
- Interactive commands and conversation statistics
- Streaming output and token-usage reporting
- Adjustable temperature and system instructions
- Colorized status and error output

## Architecture

The CLI is built on top of `threatflux-vertex-rust-sdk` and demonstrates:

- Client initialization with authentication
- Request/response handling
- Conversation history management
- Error handling and recovery
- Token usage monitoring

See [`src/bin/chat.rs`](src/bin/chat.rs) for implementation details.

## Streaming Support

The CLI supports **real-time streaming** of responses. Tokens are displayed as they're generated, providing a more
interactive experience.

### How It Works

The CLI automatically uses streaming by default. You'll see tokens appear in real-time as the model generates them:

```text
You: Write a short story about a robot
Assistant: Once upon a time, in a world where technology and humanity
intertwined seamlessly, there lived a robot named Unit-7X...
```

### Streaming Features

- **Real-time token delivery**: Tokens appear immediately as generated
- **Progress feedback**: See the model "thinking" in real-time
- **Token usage tracking**: Final chunk includes complete usage statistics
- **Error handling**: Graceful handling of network interruptions

### Technical Details

The streaming implementation uses Server-Sent Events (SSE) with the Vertex AI API:

- URL parameter: `?alt=sse` enables SSE format
- Incremental chunks: Each chunk contains a portion of the response
- Final chunk: Includes `usageMetadata` with token counts

## Additional Features

- ✅ **Real-time streaming** (SSE-based)
- Conversation save/load is not yet exposed by `vertex-chat`.
- Multimodal attachments are not yet exposed by `vertex-chat`.
- Function calling is available in the library and `vertex` CLI, not in the
  interactive chat command loop.
- Context caching is available in the library and `vertex` CLI, not in the
  interactive chat command loop.

## Other command-line programs

Both programs read `VERTEX_PROJECT_ID`, `VERTEX_REGION` and the other variables in
the [configuration guide](docs/configuration.md), not `VERTEX_PROJECT`. Run them
with `--help` for every option.

### `vertex`

#### Context caches

```bash
vertex cache create --file handbook.txt --name handbook --model gemini-3.8-flash
vertex cache list --location global
vertex cache get projects/PROJECT/locations/global/cachedContents/CACHE_ID
vertex generate --cache CACHE_ID "Summarize the travel rules"
```

- `cache create` takes the model that the cache is for with `--model` (`-m`). The
  default is `gemini-3.8-flash`. The cache is created where that model is served.
- `cache list` takes `--location` (`-l`). Without it, the command lists the
  location that serves the default model, which is usually `global`.
- `cache get`, `cache delete` and `cache update` take the full name that the
  other commands print. A bare ID means the configured region, so for a cache in
  `global` add `--region global`.
- `generate --cache` takes the full name or the ID. Use the model that the cache
  is for.

#### Thinking levels

`generate`, `stream` and `thinking-demo` take `--thinking-level` with `minimal`,
`low`, `medium`, `high` or `xhigh`. Each model accepts only some of them, and the
command refuses a level that it knows the model lacks.

| Levels | Models |
| --- | --- |
| `low` to `xhigh` | Gemini 4 Hydrogen and Neon |
| `minimal` to `xhigh` | Gemini Helium |
| `low` to `high` | Gemini 4 Carbon and Argon, Gemini 3.8 Flash and 3.7 Flash |
| `minimal` to `high` | Gemini 3.6 Flash, 3.5 Flash and 3.5 Flash-Lite |

Gemini 2.5 models take `--thinking-budget` instead. The two options cannot be
combined.

<!-- TODO batch/tuning -->

### `vertex-test`

`vertex-test test-default-model` sends one prompt to the SDK's default model,
`gemini-3.8-flash`. `--prompt` changes the prompt. The command used to be called
`test-gemini2-flash`, and that name still works.

`generate`, `stream`, `function` and `all` use the same default model. Pass
`--model` for another one, such as a Claude model with `generate` or `stream`.
