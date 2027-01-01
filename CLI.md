# Command-line programs

The `cli` feature builds three programs. This guide covers `vertex-chat`, an
interactive chat, and then the main commands of
[`vertex` and `vertex-test`](#other-command-line-programs).

## Contents

- [Install](#install)
- [Requirements](#requirements)
- [Usage](#usage)
- [Command-line options](#command-line-options)
- [Interactive commands](#interactive-commands)
- [Examples](#examples)
- [Token usage](#token-usage)
- [Troubleshooting](#troubleshooting)
- [Limits](#limits)
- [Other command-line programs](#other-command-line-programs)

## Install

```bash
cargo install --locked threatflux-vertex-rust-sdk --features cli
```

The examples below run `vertex-chat` from a clone of the repository with
`cargo run --bin vertex-chat --features cli --`. With the installed program, use
`vertex-chat` instead.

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

### Project configuration

```bash
export VERTEX_PROJECT="your-gcp-project-id"
export VERTEX_LOCATION="us-central1"  # or your preferred region
```

`vertex-chat` does not read `VERTEX_PROJECT_ID` or `VERTEX_REGION`.

## Usage

### Basic usage

```bash
cargo run --bin vertex-chat --features cli -- --project your-project-id
```

### With all options

```bash
cargo run --bin vertex-chat --features cli -- \
  --project your-project-id \
  --location us-central1 \
  --model gemini-3.8-flash \
  --temperature 0.9 \
  --max-tokens 8192 \
  --system "You are a helpful assistant"
```

### Using environment variables

If you've set `VERTEX_PROJECT` and `VERTEX_LOCATION`:

```bash
cargo run --bin vertex-chat --features cli
```

## Command-line options

```text
Options:
  -p, --project <PROJECT>          Project ID
  -l, --location <LOCATION>        Location/region
  -m, --model <MODEL>              Model to use [default: gemini-3.8-flash]
  -t, --temperature <TEMPERATURE>  Temperature (0.0 to 2.0) [default: 0.9]
  -o, --max-tokens <MAX_TOKENS>    Max output tokens [default: 8192]
  -s, --system <SYSTEM>            System instruction
  -d, --debug                      Enable debug logging
  -h, --help                       Print help
  -V, --version                    Print version
```

Without `--project`, `vertex-chat` uses `VERTEX_PROJECT`. Without `--location`, it
uses `VERTEX_LOCATION`, or `us-central1` when that is unset.

## Interactive commands

While chatting, you can use these commands:

- `help` - Show available commands
- `clear` - Clear conversation history
- `stats` - Show conversation statistics
- `temp` or `temp 1.5` - Change the temperature
- `quit` / `exit` / `bye` - Exit the chat. Ctrl+D and the end of piped input do too.

A command is the whole message, in any case. Everything else goes to the model, also
a message such as `Temperature in Paris?` or `help me with Rust`.

## Examples

### Simple chat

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

### With a system instruction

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

### Adjusting the temperature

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

## Token usage

The CLI displays token usage after each response:

```text
(tokens: 45 in, 128 out, 173 total)
```

- **in**: Prompt tokens (your input + conversation history)
- **out**: Tokens of the model's answer
- **total**: Total tokens consumed

## Troubleshooting

### Authentication errors

```text
Error: Authentication failed: No credentials found. Set GOOGLE_ACCESS_TOKEN or
GOOGLE_APPLICATION_CREDENTIALS, or run gcloud auth application-default login.
```

**Solution**: Provide one of the credentials that the message names. A file in
`GOOGLE_APPLICATION_CREDENTIALS` that cannot be loaded stops the CLI at the start
instead.

### Project not found

```text
Error: Project ID required (--project or VERTEX_PROJECT)
```

**Solution**: Provide project ID via `--project` flag or `VERTEX_PROJECT` environment variable.

### Model not available

```text
Error: HTTP error: 404 - ...
```

**Solution**: Check that the model ID is enabled for the project and available
in the selected location. Model catalogs change independently of the CLI. Use
`vertex --project <PROJECT> models list` or your provider console to inspect
current project availability, then pass the chosen ID with `--model`.

### Rate limiting

```text
Error: HTTP error: 429 - ...
```

**Solution**: Wait a moment before continuing. Consider reducing request frequency.

### Debug output

```bash
cargo run --bin vertex-chat --features cli -- --debug
```

This enables debug-level output for events the CLI and SDK emit. The SDK does
not log every request, authentication step, or response body.

## Limits

- Answers are always streamed. When a stream fails, the message and the partial
  answer are left out of the history.
- There is no way to save or load a conversation, or to attach files.
- Function calling and context caching are in the library and in `vertex`, not in
  `vertex-chat`.

## Other command-line programs

Both programs read `VERTEX_PROJECT_ID`, `VERTEX_REGION` and the other variables in
the [configuration guide](docs/configuration.md), not `VERTEX_PROJECT`. Run them
with `--help` for every option.

### `vertex`

| Command | Purpose |
| --- | --- |
| `generate` | Generate text or JSON, with a schema, a cache, thinking or Google Search |
| `stream` | Generate text and show it as it arrives, with thinking or Google Search |
| `chat` | Chat in the terminal |
| `tokens` | Count the tokens of a text |
| `cache` | Create, list, get, update and delete context caches |
| `models` | List, look up and test models, and list locations |
| `functions`, `code-exec`, `structured-output` | Call functions, run code or return structured data |
| `system-test`, `structured-test`, `thinking-demo`, `grounding-demo` | Run built-in examples |
| `config` | Show and check the configuration, or write a starter `.env` file |
| `test` | Test sign-in and the main calls |

#### Text and JSON

```bash
vertex generate --json --schema '{"type":"object","properties":{"city":{"type":"string"}}}' "Name a city"
vertex generate --stream --cache CACHE_ID "Summarize the travel rules"
vertex stream --thinking-level low --grounding "What changed in Rust this year?"
```

- `--json`, `--schema` and `--cache` (`-c`) are options of `generate` only. Pass
  `--schema` together with `--json`.
- `--thinking`, `--thinking-level`, `--thinking-budget`, `--grounding`,
  `--system`, `--temperature` and `--max-output-tokens` work with both commands.
- `generate --stream` shows the text as it arrives too, and accepts a cache. It
  ignores `--json` and `--schema`.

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

### `vertex-test`

This program sends test requests: `auth`, `generate`, `stream`, `function`, `all`,
`list-models`, `get-model`, `list-locations`, `test-default-model` and `check`.

`vertex-test test-default-model` sends one prompt to the SDK's default model,
`gemini-3.8-flash`. `--prompt` changes the prompt. The command used to be called
`test-gemini2-flash`, and that name still works.

`generate`, `stream`, `function` and `all` use the same default model. Pass
`--model` for another one, such as a Claude model with `generate` or `stream`.
