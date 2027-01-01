# Authentication and configuration

This guide documents the behavior implemented by the current source. Google
Cloud project policy, IAM, model availability, quotas, and locations remain
provider-controlled.

## Minimal environment

The quickest explicit configuration is:

```bash
export VERTEX_PROJECT_ID="your-project-id"
export VERTEX_REGION="us-central1"
export VERTEX_MODEL="a-model-available-in-that-location"
```

`Config::from_env()` requires a project ID. Region and model have SDK defaults,
but applications should set them explicitly so deployment behavior does not
depend on a crate default.

## Authentication

Every API request uses an OAuth bearer token. API-key authentication is not
implemented.

### Resolution order

`auth::from_env()` selects an authentication provider in this exact order:

1. If `GCP_PRIVATE_KEY`, `GCP_CLIENT_EMAIL`, and `GCP_CLIENT_ID` are all set,
   `EnvAuth` signs a service-account JWT and exchanges it for a token.
2. If `GOOGLE_APPLICATION_CREDENTIALS` is set, `CredentialFileAuth` reads that
   file. It can be of any [supported type](#credential-files).
3. Otherwise, `ApplicationDefaultCredentials` is constructed. When a token is
   first needed, it uses the first of these that is there:

   1. `GOOGLE_ACCESS_TOKEN`.
   2. The application default credentials file that
      `gcloud auth application-default login` writes.
   3. The active gcloud CLI identity through `gcloud auth print-access-token`.
   4. The Google Cloud metadata service for the attached default service
      account.

   The gcloud CLI is skipped only when it is missing or nobody is signed in to it.
   When it cannot be run or fails for another reason, the call fails, because the
   metadata service may stand for another account. The error gives the exit status
   but not what gcloud printed, since errors can end up in logs. An empty
   `GOOGLE_ACCESS_TOKEN` counts as unset.

Partial inline service-account variables do not select `EnvAuth`; resolution
continues to the next source.

Creating a client reads the credential file but fetches no token. A file that
`GOOGLE_APPLICATION_CREDENTIALS` names and that cannot be used fails there, with
no fallback. The provider in step 3 can be created even when no token source will
work, and the first API request then returns an authentication error.

### Credential files

`CredentialFileAuth` reads these types, from `GOOGLE_APPLICATION_CREDENTIALS` or
through `from_file` and `from_json`:

| `type` in the file | Where it comes from |
| --- | --- |
| `authorized_user` | `gcloud auth application-default login` |
| `service_account` | A service account key |
| `impersonated_service_account` | `gcloud auth application-default login --impersonate-service-account` |
| `external_account` | Workload or workforce identity federation, with a subject token from a file or a URL |
| `external_account_authorized_user` | A workforce user who signed in with gcloud |

These sources are not supported, and loading such a file returns an error:

- Federation from AWS (`environment_id`), from an executable or with a
  certificate.
- Impersonation whose source credentials impersonate another account.
- Federation with both a file and a URL as the source of the subject token.
- Credentials for a cloud other than Google Cloud, whose `universe_domain` is not
  `googleapis.com`.

A federation file names the addresses that receive tokens. Load only files from
a source you trust. The addresses that receive credentials must use HTTPS, except
on the local machine. A subject token can also come from a link-local address over
HTTP, because Azure's metadata server has no HTTPS. Sign-in requests follow no
redirects and use no proxy. When one fails, the error gives the HTTP status and a
standard OAuth error code such as `invalid_grant`, and never the rest of the reply.

Each step of a sign-in, such as a request, the gcloud CLI or reading a file, has
30 seconds. After that it counts as failed. When a renewal fails, calls keep using
the current token until it expires.

A credential file or a subject token file has to be a regular file or a link to one.
A pipe, such as `<(command)` in a shell, is refused, because nothing can stop a read
that waits for its writer. Pass the content to `CredentialFileAuth::from_json` instead.

### Local gcloud behavior

gcloud keeps two sign-ins, which can belong to different accounts. Google Cloud
documents the
[difference](https://cloud.google.com/docs/authentication/provide-credentials-adc).
The SDK prefers the first:

```bash
gcloud auth application-default login   # writes the file that the SDK reads
gcloud auth login                       # signs in the gcloud CLI itself
```

The file is `application_default_credentials.json` in `CLOUDSDK_CONFIG` when that
is set, and otherwise in `~/.config/gcloud`, or `%APPDATA%\gcloud` on Windows. If
it is there but cannot be read or used, or gives no token, the call fails. A link
whose target is gone counts as a file that cannot be read. The SDK does not go on
to the gcloud CLI, which could be signed in with another account. Earlier releases
ignored the file; see the
[2.0 migration guide](2.0-migration.md#sign-in-with-gcloud).

### Quota project

Quota and billing can count against a project other than the one in the request
path. The client sends it as `x-goog-user-project`, from the first of these:

1. `GOOGLE_CLOUD_QUOTA_PROJECT`.
2. `quota_project_id` in the credential file that gave the token.

Without either, it sends no such header. The inline service-account variables
(`EnvAuth`) and a `ServiceAccountAuth` that you construct yourself send none, even
when the variable is set. A custom provider can return a project from
`AuthProvider::quota_project`.

### Custom providers

If another credential strategy is required, implement `AuthProvider` and pass
it with `VertexClientBuilder::with_auth_provider` or
`VertexClient::with_config_and_auth_provider`.

### Production guidance

- Prefer an attached, least-privilege service account on Google Cloud so the
  metadata-service fallback can provide short-lived tokens.
- Outside Google Cloud, prefer workload identity federation or a custom provider
  of short-lived credentials over downloadable service account keys.
- If a key file is unavoidable, store it outside the repository, restrict file
  permissions, rotate it, and set `GOOGLE_APPLICATION_CREDENTIALS` to its path.
- Treat `GOOGLE_ACCESS_TOKEN`, `GCP_PRIVATE_KEY`, and credential files as
  secrets. Never commit them, put them in CLI arguments, or include them in
  diagnostic output.
- The project used in request paths comes from `Config`; it is not copied from
  the credential file. Configure the intended project explicitly.

Token providers cache tokens and refresh them before their modeled expiry.
Tokens sourced from `GOOGLE_ACCESS_TOKEN` or gcloud are treated as valid for one
hour, so applications supplying those values must keep them renewable.

## Configuration precedence

### Project

The first set variable wins:

1. `VERTEX_PROJECT_ID`
2. `GCP_PROJECT_ID`
3. `GOOGLE_CLOUD_PROJECT`

A missing project is an error.

### Region

The first set variable wins:

1. `VERTEX_REGION`
2. `VERTEX_LOCATION`
3. `VERTEX_ANTHROPIC_LOCATION`
4. `GCP_REGION`
5. `GOOGLE_CLOUD_REGION`
6. SDK default: `us-central1`

`GOOGLE_CLOUD_LOCATION` is used by some repository examples but is not read by
`Config::from_env()`. Prefer `VERTEX_REGION` for the primary client.

### Other variables

| Variable | Default | Implemented behavior |
| --- | --- | --- |
| `VERTEX_MODEL` | `gemini-3.8-flash` | Stored in `Config::model`; operations still receive a model argument explicitly |
| `VERTEX_API_VERSION` | `v1` | Version for content generation and token counting: `v1` or `v1beta1`. Features that only the beta has use it either way |
| `VERTEX_TIMEOUT` | `60` | Whole-client request timeout in seconds; invalid values fall back to 60 |
| `VERTEX_MAX_RETRIES` | `3` | Additional attempts for selected HTTP responses; invalid values fall back to 3 |
| `VERTEX_DEBUG` | unset | Sets `Config::debug` when present; does not initialize a logger by itself |
| `DEBUG` | unset | Also sets `Config::debug` when present |
| `VERTEX_BASE_URL` | regional Vertex endpoint | Overrides the endpoint base URL; intended for controlled tests or proxies |
| `VERTEX_ANTHROPIC_LOCATION` | publisher default | Anthropic publisher-location override |
| `VERTEX_ANTHROPIC_REGION` | publisher default | Alias for the Anthropic publisher-location override |

The `Config::new()` helper reads a smaller subset than `Config::from_env()`.
Use `from_env()` when environment-driven timeout, API-version, and debug
settings are expected.

## Data sharing and logging for publisher models

Some Claude models refuse requests until the project shares data with
Anthropic. `VertexClient::publisher_model_config` reads a project's
configuration of a model, and `set_publisher_model_config` changes it. The
configuration also controls logging of requests and replies to BigQuery.
Sharing data sends your prompts and replies to the provider. The SDK never turns
it on by itself.

## Explicit configuration

Construct `Config` directly when deployment configuration should not come from
ambient environment variables. Values that you set there win. Only a retry count, a
base URL or a Claude location that you leave out still comes from
`VERTEX_MAX_RETRIES`, `VERTEX_BASE_URL`, `VERTEX_ANTHROPIC_LOCATION` or
`VERTEX_ANTHROPIC_REGION`:

```rust,no_run
use threatflux_vertex_rust_sdk::{config::Config, VertexClient};

# async fn example() -> Result<(), Box<dyn std::error::Error>> {
let config = Config {
    project_id: "your-project-id".into(),
    region: "us-central1".into(),
    timeout_secs: 30,
    max_retries: 2,
    ..Config::default()
};

let client = VertexClient::new(config).await?;
# Ok(())
# }
```

[`vertex.toml.example`](../vertex.toml.example) shows the serialized shape used
by `Config::from_file`. Environment variables can still override the base URL
and Anthropic publisher location after a file is loaded.

## Publisher and model routing

The primary region is used for model requests unless a publisher-specific or
model-specific rule applies. `publisher_locations` can map publisher names to
other locations, and the two Anthropic environment overrides above set the one
for Claude.

Explicit publisher locations come first, then a primary region of `us` or `eu`,
then the model's default. Every Claude model defaults to `global`, because
regional endpoints only serve older Claude models. Gemini generation models from
Gemini 3 on also default to `global`, including IDs that this release does not
know. A location that you configure always counts. Locations hold only letters,
digits and hyphens. A client with any other value, also one from the environment,
is refused, because the value becomes part of the host name. So is a configuration
that names a publisher twice with different locations. The SDK uses the
`aiplatform.us.rep.googleapis.com` and `aiplatform.eu.rep.googleapis.com` hosts
for multi-region requests. Some recognized model IDs also have version rules. Use
`VertexClient::context_for_model` with a `ModelDescriptor` to inspect the endpoint
and resource path the SDK will use before making a request.

A context cache is created in the location of its model, by the same rules. A
bare cache ID in a generation request also means that location. The other cache
methods look up a bare ID in the primary region, so pass them the full name.

Batch and tuning jobs follow a full model name and `publisher_locations`, too.
Claude batch jobs need a single region: without a configured or named location for
Claude they start in the primary region, and with one that is no single region
they are refused. Tuning jobs otherwise start in the primary region.
Interactions run in the location that `publisher_locations` sets for `google`, or
in a primary region of `us` or `eu`, and otherwise in `global`.

Do not derive current provider availability from these routing rules.

## Timeouts and retries

The client creates one reusable `reqwest::Client` with `timeout_secs` and
`no_proxy()`.

Automatic retries occur only when the service returns one of these statuses:

- `429 Too Many Requests`
- `500 Internal Server Error`
- `502 Bad Gateway`
- `503 Service Unavailable`
- `504 Gateway Timeout`

Prediction calls, new interactions, caches, batch jobs and tuning jobs, deletions
and cache updates are sent only once, whatever the status, so that a retry cannot
start a second billable job or repeat a change. After a timeout, look for the
new resource before you try again:

- A job runs in the client's project. Call `list_in` with the location where it
  was to start, because `list` sees only the primary region.
- A cache goes to the project and location of its model. Call
  `list_caches_for_model` with the same model, because the other list methods see
  only the client's project.

No call follows a redirect.

`max_retries` counts retries after the initial request. A value of `0` disables
automatic retries. Numeric `Retry-After` seconds are honored. Otherwise delays
start at 500 milliseconds, double per attempt, and are capped at 10 seconds.
There is currently no jitter.

Connection, DNS, TLS, timeout, and body-stream errors are returned immediately
instead of being retried. Build application-level retry policy around the
operation's idempotency and your latency budget. Retried POST requests can
consume quota or produce another model response even when they are safe from a
data-mutation perspective.

## Error handling and diagnostics

Public operations return `VertexError`, including these categories:

- `Authentication`
- `Configuration`
- `Http` and `Api`
- `Request`
- `Serialization`
- `Token`
- `Streaming`
- `Io`
- `Generic`

Some error variants include provider response bodies. Those bodies can contain
request details or sensitive model output, so redact them before logging or
returning them to end users.

The library emits a few `log` and `tracing` events, for Claude requests, stream
data that cannot be parsed and failed token renewals. `Config::debug` does not
install a logger or subscriber; applications remain responsible for observability
configuration and secret redaction.

## Base URL and network controls

`VERTEX_BASE_URL` and `Config::base_url_override` bypass normal regional
endpoint construction. Only use an allowlisted HTTPS endpoint under your
control. Never accept this value from an untrusted tenant or request parameter.

The internal HTTP client calls `no_proxy()`, so conventional proxy environment
variables are ignored. Environments that require an outbound proxy need a code
change or a supported custom transport before deployment.
