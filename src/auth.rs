use crate::Timestamp;
use anyhow::{bail, ensure, Context, Result};
use async_trait::async_trait;
use jiff::SignedDuration;
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use reqwest::{header::HeaderValue, redirect::Policy, Client};
use serde::{Deserialize, Serialize};
use std::env;
use std::future::Future;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tokio::fs;
use tokio::process::Command;
use tokio::sync::{Mutex, RwLock};
use tokio::time::timeout;

mod credential_file;
mod file_read;

pub use credential_file::CredentialFileAuth;

use credential_file::{check_universe, parse_error, read_reply, require_https, send};
use file_read::read_credentials;

const CLOUD_PLATFORM_SCOPE: &str = "https://www.googleapis.com/auth/cloud-platform";

/// Authentication provider trait
#[async_trait]
pub trait AuthProvider: Send + Sync {
    /// Get an access token
    async fn get_token(&self) -> Result<String>;

    /// Refresh the token if needed
    async fn refresh_if_needed(&self) -> Result<()>;

    /// The project that quota and billing of the calls count against.
    ///
    /// The client asks after it has a token, and sends the project as
    /// `x-goog-user-project`. The default is none, which leaves the choice to
    /// the credentials.
    async fn quota_project(&self) -> Option<String> {
        None
    }
}

/// `OAuth2` token response
#[derive(Debug, Clone, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[allow(dead_code)]
    token_type: String,
    expires_in: i64,
    refresh_token: Option<String>,
}

impl TokenResponse {
    fn bearer(access_token: String) -> Self {
        Self {
            access_token,
            token_type: "Bearer".to_string(),
            expires_in: 3600,
            refresh_token: None,
        }
    }

    fn into_cached(self) -> Result<CachedToken> {
        let expires_at = token_expiration(Timestamp::now(), self.expires_in)?;
        CachedToken::new(self.access_token, expires_at)
    }
}

/// Validate provider-controlled expiry without panicking or replacing a cached token.
fn token_expiration(now: Timestamp, seconds: i64) -> Result<Timestamp> {
    now.checked_add(SignedDuration::from_secs(seconds))
        .context("OAuth token lifetime exceeds the supported timestamp range")
}

/// Cached token
#[derive(Debug, Clone)]
struct CachedToken {
    access_token: String,
    expires_at: Timestamp,
}

impl CachedToken {
    /// Accept a token that calls can use, so that no other one replaces a token
    /// that still works.
    fn new(access_token: String, expires_at: Timestamp) -> Result<Self> {
        ensure!(!access_token.trim().is_empty(), "Sign-in returned an empty access token");
        ensure!(
            HeaderValue::from_str(&access_token).is_ok(),
            "Sign-in returned an access token that does not fit in a header"
        );
        ensure!(
            expires_at > Timestamp::now(),
            "Sign-in returned an access token that has already expired"
        );
        Ok(Self { access_token, expires_at })
    }
}

/// Keeps a token and lets one caller at a time renew it.
#[derive(Default)]
struct TokenCache {
    token: RwLock<Option<CachedToken>>,
    /// Held during a renewal. Keeps why the last one failed.
    renewal: Mutex<Option<String>>,
    /// How many renewals have ended, with a token or an error.
    ended: AtomicU64,
}

impl TokenCache {
    /// Whether there is a token that lasts longer than the given time.
    async fn outlasts(&self, margin: SignedDuration) -> bool {
        self.token
            .read()
            .await
            .as_ref()
            .is_some_and(|token| token.expires_at.duration_since(Timestamp::now()) > margin)
    }

    async fn get(&self) -> Result<String> {
        let token = self.token.read().await;
        token.as_ref().map(|token| token.access_token.clone()).context("No token available")
    }

    /// Renew the token with `fetch` when it is missing or about to expire.
    ///
    /// Callers that waited for a renewal share its outcome.
    async fn renew(&self, fetch: impl Future<Output = Result<CachedToken>> + Send) -> Result<()> {
        let margin = SignedDuration::from_mins(5);
        let ended = self.ended.load(Ordering::Acquire);
        if self.outlasts(margin).await {
            return Ok(());
        }
        let mut failure = self.renewal.lock().await;
        let waited = self.ended.load(Ordering::Acquire) != ended;
        // A new token can last less than the margin. It is good for these calls
        // all the same, and later ones renew it early.
        let enough = if waited && failure.is_none() { SignedDuration::ZERO } else { margin };
        if self.outlasts(enough).await {
            return Ok(());
        }
        let shared =
            failure.as_ref().filter(|_| waited).map(|error| anyhow::anyhow!(error.clone()));
        let error = if let Some(error) = shared {
            error
        } else {
            let result = fetch.await;
            *failure = result.as_ref().err().map(|error| format!("{error:#}"));
            let error = match result {
                Ok(token) => {
                    *self.token.write().await = Some(token);
                    None
                }
                error => error.err(),
            };
            self.ended.fetch_add(1, Ordering::Release);
            let Some(error) = error else { return Ok(()) };
            error
        };
        drop(failure);
        if self.outlasts(SignedDuration::ZERO).await {
            tracing::warn!("Could not renew a token that is about to expire: {error:#}");
            return Ok(());
        }
        Err(error)
    }
}

/// How long one step of a sign-in may take. Every call waits for them.
const STEP_TIMEOUT: Duration = Duration::from_secs(30);

/// Give up on a step that has no deadline of its own.
async fn in_time<T>(step: impl Future<Output = std::io::Result<T>> + Send) -> std::io::Result<T> {
    timeout(STEP_TIMEOUT, step).await.unwrap_or_else(|_| {
        let message = format!("no answer within {} seconds", STEP_TIMEOUT.as_secs());
        Err(std::io::Error::new(ErrorKind::TimedOut, message))
    })
}

/// A client for sign-in requests.
///
/// They cannot hang, since every call waits for them. They follow no redirects,
/// which could carry a credential to an address that nobody checked, and use no
/// proxy, because the metadata service and local addresses have no HTTPS.
fn http_client() -> Result<Client> {
    Client::builder()
        .timeout(STEP_TIMEOUT)
        .redirect(Policy::none())
        .no_proxy()
        .build()
        .context("Failed to create the HTTP client for sign-in")
}

/// Service account key structure
#[derive(Debug, Clone, Deserialize, Serialize)]
struct ServiceAccountKey {
    #[serde(rename = "type")]
    key_type: String,
    project_id: String,
    private_key_id: String,
    private_key: String,
    client_email: String,
    client_id: String,
    auth_uri: String,
    token_uri: String,
    auth_provider_x509_cert_url: String,
    client_x509_cert_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    universe_domain: Option<String>,
}

/// JWT Claims for service account
#[derive(Debug, Serialize)]
struct Claims {
    iss: String,
    sub: String,
    scope: String,
    aud: String,
    exp: i64,
    iat: i64,
}

/// Environment variable based authentication
pub struct EnvAuth {
    client: Client,
    token: TokenCache,
    private_key: String,
    client_email: String,
    #[allow(dead_code)]
    client_id: String,
    #[allow(dead_code)]
    project_id: Option<String>,
}

impl EnvAuth {
    /// Create from environment variables
    ///
    /// # Errors
    ///
    /// Returns an error when any of the required environment variables are
    /// missing.
    // Preserve the established async API even when the implementation is synchronous.
    #[allow(clippy::unused_async, clippy::unused_async_trait_impl)]
    pub async fn new() -> Result<Self> {
        // Required environment variables
        let private_key =
            env::var("GCP_PRIVATE_KEY").context("GCP_PRIVATE_KEY environment variable not set")?;
        let client_email = env::var("GCP_CLIENT_EMAIL")
            .context("GCP_CLIENT_EMAIL environment variable not set")?;
        let client_id =
            env::var("GCP_CLIENT_ID").context("GCP_CLIENT_ID environment variable not set")?;

        // Optional project ID (can be set separately)
        let project_id = env::var("VERTEX_PROJECT_ID").ok();

        Ok(Self {
            client: http_client()?,
            token: TokenCache::default(),
            private_key,
            client_email,
            client_id,
            project_id,
        })
    }

    /// Generate JWT token
    ///
    /// # Errors
    ///
    /// Returns an error when the private key cannot be parsed or the JWT cannot
    /// be encoded.
    fn generate_jwt(&self) -> Result<String> {
        let now = Timestamp::now();
        let exp = token_expiration(now, 3600)?;

        let claims = Claims {
            iss: self.client_email.clone(),
            sub: self.client_email.clone(),
            scope: CLOUD_PLATFORM_SCOPE.to_string(),
            aud: "https://oauth2.googleapis.com/token".to_string(),
            exp: exp.as_second(),
            iat: now.as_second(),
        };

        // Parse the private key (handle both escaped and unescaped newlines)
        let private_key = self.private_key.replace("\\n", "\n").replace("\\\\n", "\n");

        let key = EncodingKey::from_rsa_pem(private_key.as_bytes())
            .context("Failed to parse private key")?;

        let header = Header::new(Algorithm::RS256);
        encode(&header, &claims, &key).context("Failed to encode JWT")
    }

    /// Exchange JWT for access token
    ///
    /// # Errors
    ///
    /// Returns an error when the HTTP request fails or the response cannot be
    /// parsed.
    async fn exchange_jwt_for_token(&self, jwt: &str) -> Result<TokenResponse> {
        let params =
            [("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"), ("assertion", jwt)];

        send(
            self.client.post("https://oauth2.googleapis.com/token").form(&params),
            "Token exchange",
        )
        .await
    }
}

#[async_trait]
impl AuthProvider for EnvAuth {
    async fn get_token(&self) -> Result<String> {
        self.refresh_if_needed().await?;
        self.token.get().await
    }

    async fn refresh_if_needed(&self) -> Result<()> {
        self.token
            .renew(async {
                let jwt = self.generate_jwt()?;
                self.exchange_jwt_for_token(&jwt).await?.into_cached()
            })
            .await
    }
}

/// Service account authentication
pub struct ServiceAccountAuth {
    client: Client,
    key: ServiceAccountKey,
    token: TokenCache,
}

impl ServiceAccountAuth {
    /// Create from service account key file
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be read, the JSON payload is
    /// malformed, or its token address does not use HTTPS.
    pub async fn from_file(path: impl AsRef<Path>) -> Result<Self> {
        let key_data = read_credentials(path.as_ref())
            .await
            .context("Failed to read service account key file")?;

        Self::from_json(&key_data).await
    }

    /// Create from service account key JSON string
    ///
    /// # Errors
    ///
    /// Returns an error when the JSON payload cannot be parsed into a service
    /// account key, when its token address does not use HTTPS, or when it is
    /// for a cloud other than Google Cloud.
    // Preserve the established async API even when the implementation is synchronous.
    #[allow(clippy::unused_async, clippy::unused_async_trait_impl)]
    pub async fn from_json(json: &str) -> Result<Self> {
        let key: ServiceAccountKey = serde_json::from_str(json)
            .map_err(|error| parse_error("service account key", &error))?;
        require_https(&key.token_uri)?;
        check_universe(key.universe_domain.as_deref())?;

        Ok(Self { client: http_client()?, key, token: TokenCache::default() })
    }

    async fn expires_at(&self) -> Option<Timestamp> {
        self.token.token.read().await.as_ref().map(|token| token.expires_at)
    }

    /// Generate JWT token
    ///
    /// # Errors
    ///
    /// Returns an error when the private key cannot be parsed or the JWT cannot
    /// be encoded.
    fn generate_jwt(&self) -> Result<String> {
        let now = Timestamp::now();
        let exp = token_expiration(now, 3600)?;

        let claims = Claims {
            iss: self.key.client_email.clone(),
            sub: self.key.client_email.clone(),
            scope: CLOUD_PLATFORM_SCOPE.to_string(),
            aud: self.key.token_uri.clone(),
            exp: exp.as_second(),
            iat: now.as_second(),
        };

        let key = EncodingKey::from_rsa_pem(self.key.private_key.as_bytes())
            .context("Failed to parse private key")?;

        let header = Header::new(Algorithm::RS256);
        encode(&header, &claims, &key).context("Failed to encode JWT")
    }

    /// Exchange JWT for access token
    ///
    /// # Errors
    ///
    /// Returns an error when the HTTP exchange fails or the response body
    /// cannot be parsed into a `TokenResponse`.
    async fn exchange_jwt_for_token(&self, jwt: &str) -> Result<TokenResponse> {
        let params =
            [("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"), ("assertion", jwt)];

        send(self.client.post(&self.key.token_uri).form(&params), "Token exchange").await
    }
}

#[async_trait]
impl AuthProvider for ServiceAccountAuth {
    async fn get_token(&self) -> Result<String> {
        self.refresh_if_needed().await?;
        self.token.get().await
    }

    async fn refresh_if_needed(&self) -> Result<()> {
        self.token
            .renew(async {
                let jwt = self.generate_jwt()?;
                self.exchange_jwt_for_token(&jwt).await?.into_cached()
            })
            .await
    }
}

/// Application Default Credentials
///
/// Uses the first of these that is there: `GOOGLE_ACCESS_TOKEN`, the file that
/// `gcloud auth application-default login` writes, the account that the gcloud
/// CLI is signed in with, and the metadata service of Google Cloud. A file that
/// does not work is an error, because the next source may be another account.
pub struct ApplicationDefaultCredentials {
    client: Client,
    /// The loaded file, or why it cannot be used.
    file: Option<std::result::Result<CredentialFileAuth, String>>,
    /// Whether the cached token came from the file. A failed renewal keeps that
    /// token, so this changes only together with it.
    file_in_use: AtomicBool,
    token: TokenCache,
}

impl ApplicationDefaultCredentials {
    /// Create new ADC provider
    ///
    /// # Errors
    ///
    /// Propagates errors encountered while initializing the HTTP client.
    pub async fn new() -> Result<Self> {
        let file = match credential_file::well_known_file() {
            Some(path) => match CredentialFileAuth::from_well_known_file(&path).await {
                // Only a file that is not there leaves the choice to the next source.
                Err(error) if is_missing(&error) && is_absent(&path).await => None,
                file => Some(file.map_err(|error| format!("{error:#}"))),
            },
            None => None,
        };
        Ok(Self {
            client: http_client()?,
            file,
            file_in_use: AtomicBool::new(false),
            token: TokenCache::default(),
        })
    }

    /// Try to get token from various sources
    ///
    /// # Errors
    ///
    /// Returns an error when none of the supported mechanisms produce a token.
    async fn fetch_token(&self) -> Result<CachedToken> {
        // Try environment variable first
        let token = env::var("GOOGLE_ACCESS_TOKEN").ok();
        if let Some(token) = token.filter(|token| !token.trim().is_empty()) {
            let token = TokenResponse::bearer(token).into_cached()?;
            self.file_in_use.store(false, Ordering::Relaxed);
            return Ok(token);
        }

        // Try the application default credentials that gcloud stored
        if let Some(file) = &self.file {
            // Going on could switch to another account.
            let file = file.as_ref().map_err(|error| anyhow::anyhow!(error.clone()))?;
            let token = file.fetch_token().await.context(
                "Application default credentials failed. \
                 Run gcloud auth application-default login to renew them",
            )?;
            self.file_in_use.store(true, Ordering::Relaxed);
            return Ok(token);
        }

        // Try gcloud auth token
        if let Some(token) = gcloud_token().await? {
            return TokenResponse::bearer(token).into_cached();
        }

        // Try metadata service (for GCE/Cloud Run/Cloud Functions)
        let metadata_url = "http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token";
        if let Ok(response) = self
            .client
            .get(metadata_url)
            .header("Metadata-Flavor", "Google")
            .timeout(Duration::from_secs(2))
            .send()
            .await
        {
            if response.status().is_success() {
                return read_reply::<TokenResponse>(response, "Metadata service")
                    .await?
                    .into_cached();
            }
        }

        anyhow::bail!(
            "No credentials found. Set GOOGLE_ACCESS_TOKEN or GOOGLE_APPLICATION_CREDENTIALS, \
             or run gcloud auth application-default login."
        )
    }
}

/// The token of the gcloud CLI, or `None` when there is no CLI or nobody signed in.
///
/// Any other failure is an error, because the next source may be another account.
async fn gcloud_token() -> Result<Option<String>> {
    // Giving up on the CLI also ends its process.
    let mut command = Command::new("gcloud");
    command.args(["auth", "print-access-token"]).kill_on_drop(true);
    let output = match in_time(command.output()).await {
        Err(error) if error.kind() == ErrorKind::NotFound && !has_gcloud().await => {
            return Ok(None)
        }
        output => output.context("Failed to run gcloud auth print-access-token")?,
    };
    if output.status.success() {
        let token = String::from_utf8(output.stdout)?.trim().to_string();
        ensure!(!token.is_empty(), "gcloud auth print-access-token returned no token");
        return Ok(Some(token));
    }
    // Errors end up in logs, and what the CLI prints can name accounts or paths.
    let message = String::from_utf8_lossy(&output.stderr);
    if message.contains("do not currently have an active account") {
        return Ok(None);
    }
    bail!(
        "gcloud auth print-access-token failed ({}). Run it in a terminal to see why",
        output.status
    )
}

/// Whether a gcloud CLI is there that did not start, such as a broken link or a
/// script without its interpreter.
async fn has_gcloud() -> bool {
    // Windows looks for other file names than this one.
    if cfg!(unix) {
        for directory in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
            if fs::symlink_metadata(directory.join("gcloud")).await.is_ok() {
                return true;
            }
        }
    }
    false
}

fn is_missing(error: &anyhow::Error) -> bool {
    let error = error.root_cause().downcast_ref::<std::io::Error>();
    error.is_some_and(|error| error.kind() == ErrorKind::NotFound)
}

/// Whether nothing has this path.
///
/// Reading through a link whose target is gone, such as an unmounted volume, also
/// says "not found". That counts as a file, for a link anywhere in the path.
async fn is_absent(path: &Path) -> bool {
    for entry in path.ancestors() {
        match fs::symlink_metadata(entry).await {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => return false,
            // The path ends in this directory, unless it is a broken link.
            Ok(_) => return entry != path && fs::metadata(entry).await.is_ok(),
        }
    }
    true
}

#[async_trait]
impl AuthProvider for ApplicationDefaultCredentials {
    async fn get_token(&self) -> Result<String> {
        self.refresh_if_needed().await?;
        self.token.get().await
    }

    async fn refresh_if_needed(&self) -> Result<()> {
        self.token.renew(self.fetch_token()).await
    }

    async fn quota_project(&self) -> Option<String> {
        match &self.file {
            Some(Ok(file)) if self.file_in_use.load(Ordering::Relaxed) => {
                file.quota_project().await
            }
            _ => credential_file::env_quota_project(),
        }
    }
}

/// Create an auth provider from environment
///
/// # Errors
///
/// Returns an error when none of the supported credential sources can be
/// created successfully.
pub async fn from_env() -> Result<Box<dyn AuthProvider>> {
    // Try environment variables first
    if env::var("GCP_PRIVATE_KEY").is_ok()
        && env::var("GCP_CLIENT_EMAIL").is_ok()
        && env::var("GCP_CLIENT_ID").is_ok()
    {
        return Ok(Box::new(EnvAuth::new().await?));
    }

    // Try a credential file
    if let Some(path) = env::var_os("GOOGLE_APPLICATION_CREDENTIALS") {
        return Ok(Box::new(CredentialFileAuth::from_file(path).await?));
    }

    // Fall back to ADC
    Ok(Box::new(ApplicationDefaultCredentials::new().await?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mockito::Matcher;
    use std::sync::LazyLock;

    static ENV_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

    #[test]
    fn provider_lifetime_bounds_are_fallible_and_keep_zero_and_negative_semantics() {
        let now: Timestamp = "2026-11-18T00:00:00Z".parse().unwrap();
        for seconds in [i64::MAX, i64::MIN, 300_000_000_000] {
            assert!(token_expiration(now, seconds).is_err());
        }
        assert_eq!(token_expiration(now, 0).unwrap(), now);
        assert_eq!(token_expiration(now, -1).unwrap().as_second(), now.as_second() - 1);
        assert_eq!(token_expiration(now, 3600).unwrap().as_second(), now.as_second() + 3600);
    }

    #[tokio::test]
    async fn a_token_outlives_a_failed_renewal() {
        let cache = TokenCache::default();
        let expiring = CachedToken {
            access_token: "old".to_owned(),
            expires_at: token_expiration(Timestamp::now(), 60).unwrap(),
        };
        cache.renew(async { Ok(expiring) }).await.unwrap();
        cache.renew(async { anyhow::bail!("busy") }).await.unwrap();
        assert_eq!(cache.get().await.unwrap(), "old");

        let empty = TokenCache::default();
        let error = empty.renew(async { anyhow::bail!("busy") }).await.unwrap_err();
        assert_eq!(error.to_string(), "busy");
    }

    #[tokio::test]
    async fn an_unexpected_reply_is_not_repeated_either() {
        let mut server = mockito::Server::new_async().await;
        let body =
            r#"{"access_token": "t", "token_type": "Bearer", "expires_in": "private-marker"}"#;
        let reply = server.mock("GET", "/").with_body(body).create_async().await;
        let request = http_client().unwrap().get(server.url());
        let error = send::<TokenResponse>(request, "Token refresh").await.unwrap_err();
        let error = format!("{error:#}");
        assert!(error.contains("unexpected reply") && !error.contains("private"), "{error}");
        reply.assert_async().await;
        drop(server);
    }

    #[tokio::test]
    async fn callers_share_a_token_that_lasts_less_than_the_margin() {
        let cache = TokenCache::default();
        let renewals = AtomicU64::new(0);
        let renew = || {
            cache.renew(async {
                let number = renewals.fetch_add(1, Ordering::Relaxed);
                tokio::time::sleep(Duration::from_millis(20)).await;
                let expires_at = token_expiration(Timestamp::now(), 60)?;
                Ok(CachedToken { access_token: number.to_string(), expires_at })
            })
        };
        for batch in 1..=2 {
            let results = futures_util::future::join_all((0..5).map(|_| renew())).await;
            assert!(results.iter().all(Result::is_ok));
            // A later batch still renews early.
            assert_eq!(renewals.load(Ordering::Relaxed), batch);
        }
        assert_eq!(cache.get().await.unwrap(), "1");
    }

    #[tokio::test]
    async fn callers_share_a_failed_renewal() {
        let cache = TokenCache::default();
        let attempts = std::sync::atomic::AtomicU32::new(0);
        let calls = (0..5).map(|_| {
            cache.renew(async {
                attempts.fetch_add(1, Ordering::Relaxed);
                tokio::time::sleep(Duration::from_millis(20)).await;
                anyhow::bail!("busy")
            })
        });
        let results = futures_util::future::join_all(calls).await;
        assert!(results.iter().all(Result::is_err));
        assert_eq!(attempts.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn service_account_rejects_http_lifetime_overflow_without_replacing_cached_token() {
        for seconds in [300_000_000_000_i64, i64::MAX, 3600] {
            let mut server = mockito::Server::new_async().await;
            let token_mock = server.mock("POST", "/token")
                .expect(1).with_status(200).with_header("content-type", "application/json")
                .with_body(serde_json::json!({"access_token": "fixture-new", "token_type": "Bearer", "expires_in": seconds}).to_string())
                .create_async().await;
            let key = ServiceAccountKey {
                key_type: "test_service_account".to_owned(),
                project_id: "demo".to_owned(),
                private_key_id: "fixture".to_owned(),
                private_key: generate_private_key_pem(),
                client_email: "fixture@example.com".to_owned(),
                client_id: "fixture".to_owned(),
                auth_uri: "https://example.invalid/auth".to_owned(),
                token_uri: format!("{}/token", server.url()),
                auth_provider_x509_cert_url: String::new(),
                client_x509_cert_url: String::new(),
                universe_domain: None,
            };
            let auth =
                ServiceAccountAuth::from_json(&serde_json::to_string(&key).unwrap()).await.unwrap();
            *auth.token.token.write().await = Some(CachedToken {
                access_token: "fixture-old".to_owned(),
                expires_at: Timestamp::now(),
            });
            let result = auth.refresh_if_needed().await;
            if seconds == 3600 {
                result.expect("ordinary provider lifetime remains valid");
                assert_eq!(auth.get_token().await.unwrap(), "fixture-new");
            } else {
                assert!(result.is_err());
                assert_eq!(
                    auth.token.token.read().await.as_ref().unwrap().access_token,
                    "fixture-old"
                );
            }
            token_mock.assert_async().await;
            drop(auth);
            drop(token_mock);
            drop(server);
        }
    }

    fn generate_private_key_pem() -> String {
        let header = ["-----BEGIN", "PRIVATE KEY-----"].join(" ");
        let footer = ["-----END", "PRIVATE KEY-----"].join(" ");
        let body = [
            "MIIEvgIBADANBgkqhkiG9w0BAQEFAASCBKgwggSkAgEAAoIBAQCb9bNeSf7NkFbM",
            "kNcFtRzTpHdI3Umsrs97YolVqmbuMxtw08Xdd7iup2P0vQ/EDyHJjcAZ4BykXxQ7",
            "gP+CuIgQ4f3DSv+Gw6+KUCyDG6tJIBN1nGe2O66w+VZ7frs3U1w+v0yMBOdUc6/n",
            "d3IkScQFTepYXZYO0pMZV3l3g0aZWxxt3pnaF0JJwJI1lLTocBBDxTpCcj7tMOVn",
            "zHM3/kyva0/RyAUMjN7BOldPWeSFZs4AY6gZZ4QNt+Y4DwERXqD/91ee3iVYh5MP",
            "nOt8BDoZYZIbR2eGF+IVcYXaSpzjmKT6qxrc9U8J2JPYQnhNlZJ6UkaMEN+guB2j",
            "F8R4688vAgMBAAECggEABWCBuCD993FgBLqDp084uLVFZY43kYwPXDYn/Pucg97g",
            "NdIfUsTjaaYcxJ3WEtDgvdW0x0+aPTKH/Is0g/m/uzFHcfm+eJN7lF2yQyzriWBh",
            "O19Slg5VtgVKrYRPiRdHKWSoC3XJ0fgRGv5bwZOHfhVTHIvRdh5dcvS4m927S+Mx",
            "+fJxR2VDp+FEWEFDf9jTU6xMXUrGuhk+vg0jJ877lE3hF7MUFNdgFTlQo4xDiBGm",
            "2PEEf7OeK4dlyWRKXM4b+9kvq5WWKCVATK2VKfTbuEiXxZ1yS2ZdCD5Gmyzw9GkS",
            "TvOzKS5rZUCre4sHTZD/LbfOXxi8x/MNI4oS0Dj1JQKBgQDS11qCzF9IaeB13dPU",
            "BOPIE22BsHSP+FnGpa1/WkXry0ZbmKmzszKyXII2UxbZf+oKNj5zj4C2HpdZ/Dav",
            "al5AfnwuF4DqfqvCk/NoW3pv50v5qgUx1HuRSXANUeXUHpuvdvxfUmsaKVc43fKi",
            "PVCYwA5oLid+Hh6X3Cum8MiVzQKBgQC9XSOXCyoekTKftgGZqusJiNC4cl1OU4FQ",
            "WY8m+GL2o/cF1Q5BCwK3AQcAM2SgmHj6jzAzuILVDinb9rk/APbiPQdsvcaDrR2l",
            "xvaEXnQvsiJHWmdwV/kPEjdrHMD+xgE9V/KzDqNLLW2dWNvkRZl4FrgaijMKFBhZ",
            "6351Tid86wKBgCOvNy50EJxc7xSD2tpDiZnPT/VnPBMx4V/xoo+vY64o1VujVvWH",
            "Gsl9RryTC4b8U0wvKhq86vfn7Y3ZVhgSVKltvu6+I5+MmN1x1PyQnwRZjU5QLFjm",
            "sZNBbqmSdueT1p238bbgaCghXxXM2sgCwKVZvBZ92UlLJ7pkFS9ICWrxAoGBALjZ",
            "AHLjHRx1lDs/SdSdeY33FffW+6oH7cVnh0v9T21/pRT2Y1Gu09mckR7rDCGQdRfx",
            "SpZSWLRtfQMRlscfw+AYvvSxU+UZykUXMXEJWtVsR/XrE+oglijWGW7fxK1uz6r3",
            "/Rw4/8HU+JmOMihkoGkPlGuj2CrQbuzn6qvLvNQ9AoGBAJFU3HozsMWiLo0rnBZR",
            "WKURgiOeBiJzxdNYafS1nf9eSDjU92tjLF7XBqQ5GR+xnC7MnL44AFi31bSjLmhP",
            "B8m74f2mNXSyo44uKGx2qWJqi8d28hPDD34T+QBjb/swoLtJuwm+/u4KdXW2GPW6",
            "WzbfODBRVp0yJnL25COgcoTF",
        ]
        .join("\n");
        format!("{header}\n{body}\n{footer}\n")
    }

    fn reset_env() {
        for key in [
            "GOOGLE_ACCESS_TOKEN",
            "GCP_PRIVATE_KEY",
            "GCP_CLIENT_EMAIL",
            "GCP_CLIENT_ID",
            "GOOGLE_APPLICATION_CREDENTIALS",
            "GOOGLE_CLOUD_QUOTA_PROJECT",
        ] {
            env::remove_var(key);
        }
        // Keep the credentials of whoever runs the tests out of them.
        env::set_var("CLOUDSDK_CONFIG", "/nonexistent");
    }

    #[tokio::test]
    async fn adc_prefers_env_and_caches_token() {
        let _guard = ENV_LOCK.lock().await;
        reset_env();
        env::set_var("GOOGLE_ACCESS_TOKEN", "token-one");

        let adc = ApplicationDefaultCredentials::new().await.unwrap();
        let first = adc.get_token().await.unwrap();
        assert_eq!(first, "token-one");

        // Subsequent lookups should use cached token, not updated env var.
        env::set_var("GOOGLE_ACCESS_TOKEN", "token-two");
        let second = adc.get_token().await.unwrap();
        assert_eq!(second, "token-one");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_gcloud_cli_that_fails_does_not_switch_the_account() {
        use std::os::unix::fs::PermissionsExt;

        let _guard = ENV_LOCK.lock().await;
        reset_env();
        let directory = tempfile::tempdir().unwrap();
        let gcloud = directory.path().join("gcloud");
        let path = env::var_os("PATH").unwrap_or_default();
        env::set_var("PATH", directory.path());
        let mut results = Vec::new();
        for script in [
            "echo private-marker; echo private-marker >&2; exit 3",
            "exit 0",
            "echo 'ERROR: You do not currently have an active account selected.' >&2; exit 1",
            "echo cli-token",
        ] {
            std::fs::write(&gcloud, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&gcloud, std::fs::Permissions::from_mode(0o755)).unwrap();
            results.push(gcloud_token().await.map_err(|error| error.to_string()));
        }
        std::fs::set_permissions(&gcloud, std::fs::Permissions::from_mode(0o644)).unwrap();
        let not_executable = gcloud_token().await.map_err(|error| error.to_string());
        std::fs::remove_file(&gcloud).unwrap();
        std::os::unix::fs::symlink(directory.path().join("unmounted"), &gcloud).unwrap();
        let broken_link = gcloud_token().await.map_err(|error| error.to_string());
        std::fs::remove_file(&gcloud).unwrap();
        results.push(gcloud_token().await.map_err(|error| error.to_string()));
        env::set_var("PATH", path);

        let failed = results[0].as_ref().unwrap_err();
        assert!(failed.contains("print-access-token failed (exit status: 3)"), "{failed}");
        assert!(!failed.contains("private-marker"), "{failed}");
        assert!(results[1].is_err());
        assert!(not_executable.unwrap_err().contains("Failed to run gcloud"));
        assert!(broken_link.unwrap_err().contains("Failed to run gcloud"));
        assert_eq!(results[2..], [Ok(None), Ok(Some("cli-token".to_string())), Ok(None)]);
    }

    /// Keeps the text of all warnings.
    #[cfg(unix)]
    #[derive(Clone, Default)]
    struct Warnings(std::sync::Arc<std::sync::Mutex<String>>);

    #[cfg(unix)]
    impl tracing::field::Visit for Warnings {
        fn record_debug(&mut self, _: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            use std::fmt::Write;
            writeln!(self.0.lock().unwrap(), "{value:?}").unwrap();
        }
    }

    #[cfg(unix)]
    impl tracing::Subscriber for Warnings {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() == tracing::Level::WARN
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            event.record(&mut self.clone());
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_failed_renewal_does_not_repeat_what_gcloud_said() {
        use std::os::unix::fs::PermissionsExt;

        let _guard = ENV_LOCK.lock().await;
        reset_env();
        let directory = tempfile::tempdir().unwrap();
        let gcloud = directory.path().join("gcloud");
        std::fs::write(&gcloud, "#!/bin/sh\necho private-marker >&2; exit 3\n").unwrap();
        std::fs::set_permissions(&gcloud, std::fs::Permissions::from_mode(0o755)).unwrap();
        let adc = ApplicationDefaultCredentials::new().await.unwrap();
        let expires_at = token_expiration(Timestamp::now(), 60).unwrap();
        let token = CachedToken::new("old".to_string(), expires_at).unwrap();
        *adc.token.token.write().await = Some(token);

        let path = env::var_os("PATH").unwrap_or_default();
        env::set_var("PATH", directory.path());
        // Tracing must know the warning before somebody listens. Otherwise a test
        // on another thread, where nobody does, can switch it off.
        let unheard = adc.get_token().await;
        let warnings = Warnings::default();
        let listening = tracing::subscriber::set_default(warnings.clone());
        let heard = adc.get_token().await;
        drop(listening);
        env::set_var("PATH", path);

        assert_eq!((unheard.unwrap().as_str(), heard.unwrap().as_str()), ("old", "old"));
        let warnings = warnings.0.lock().unwrap().clone();
        assert!(warnings.contains("print-access-token failed (exit status: 3)"), "{warnings}");
        assert!(!warnings.contains("private-marker"), "{warnings}");
    }

    /// Call three times at once with a gcloud CLI that never answers.
    ///
    /// Returns the results, and the process IDs of the CLI.
    #[cfg(unix)]
    async fn call_with_a_stalled_gcloud(
        token: Option<CachedToken>,
    ) -> (Vec<Result<String>>, Vec<String>) {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().unwrap();
        let gcloud = directory.path().join("gcloud");
        let pids = directory.path().join("pids");
        let script = format!("#!/bin/sh\necho $$ >> '{}'\nexec /bin/sleep 600\n", pids.display());
        std::fs::write(&gcloud, script).unwrap();
        std::fs::set_permissions(&gcloud, std::fs::Permissions::from_mode(0o755)).unwrap();
        let adc = ApplicationDefaultCredentials::new().await.unwrap();
        *adc.token.token.write().await = token;

        let path = env::var_os("PATH").unwrap_or_default();
        env::set_var("PATH", directory.path());
        let calls = tokio::spawn(async move {
            futures_util::future::join_all((0..3).map(|_| adc.get_token())).await
        });
        let started = || std::fs::read_to_string(&pids).unwrap_or_default();
        let launch = timeout(Duration::from_secs(10), async {
            while !started().ends_with('\n') {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        let launched = launch.await.is_ok();
        // From here on, time jumps to the next deadline.
        tokio::time::pause();
        let results = calls.await.unwrap();
        tokio::time::resume();
        env::set_var("PATH", path);
        assert!(launched, "the CLI did not start: {results:?}");
        (results, started().lines().map(ToString::to_string).collect())
    }

    #[cfg(unix)]
    async fn has_ended(pid: &str) -> bool {
        for _ in 0..500 {
            let mut check = Command::new("/bin/sh");
            check.args(["-c", "kill -0 \"$0\" 2>/dev/null", pid]);
            if !check.status().await.unwrap().success() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_gcloud_cli_that_stalls_does_not_block_the_callers() {
        let _guard = ENV_LOCK.lock().await;
        reset_env();
        let expires_at = token_expiration(Timestamp::now(), 60).unwrap();
        let token = CachedToken::new("old".to_string(), expires_at).unwrap();
        let (valid, first) = call_with_a_stalled_gcloud(Some(token)).await;
        let (empty, second) = call_with_a_stalled_gcloud(None).await;

        for result in valid {
            assert_eq!(result.unwrap(), "old");
        }
        for result in empty {
            // Not the message of the next source.
            let error = format!("{:#}", result.unwrap_err());
            assert!(error.contains("Failed to run gcloud"), "{error}");
            assert!(error.contains("no answer within 30 seconds"), "{error}");
        }
        for pids in [first, second] {
            assert_eq!(pids.len(), 1, "the callers share one run");
            assert!(has_ended(&pids[0]).await, "the CLI still runs");
        }
    }

    /// Put a gcloud CLI into the directory that is signed in, and leaves a file
    /// behind when it is asked.
    #[cfg(unix)]
    fn write_signed_in_gcloud(directory: &Path) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;

        let asked = directory.join("asked");
        let gcloud = directory.join("gcloud");
        let script = format!("#!/bin/sh\n: > '{}'\necho other-account\n", asked.display());
        std::fs::write(&gcloud, script).unwrap();
        std::fs::set_permissions(&gcloud, std::fs::Permissions::from_mode(0o755)).unwrap();
        asked
    }

    #[cfg(unix)]
    async fn adc_token_with(configuration: &Path) -> Result<String> {
        env::set_var("CLOUDSDK_CONFIG", configuration);
        ApplicationDefaultCredentials::new().await?.get_token().await
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_unreadable_file_is_an_error_and_no_other_source_is_asked() {
        let _guard = ENV_LOCK.lock().await;
        reset_env();
        let directory = tempfile::tempdir().unwrap();
        let asked = write_signed_in_gcloud(directory.path());
        let path = env::var_os("PATH").unwrap_or_default();
        env::set_var("PATH", directory.path());

        // Without a file, the CLI is the next source.
        let mut missing = Vec::new();
        for configuration in [directory.path(), &directory.path().join("no/such/directory")] {
            let token = adc_token_with(configuration).await;
            missing.push((token, std::fs::remove_file(&asked).is_ok()));
        }
        let file = directory.path().join("application_default_credentials.json");
        std::fs::create_dir(&file).unwrap();
        let unreadable = adc_token_with(directory.path()).await;
        // The same goes for a configuration directory that is a file.
        env::set_var("CLOUDSDK_CONFIG", directory.path().join("gcloud"));
        let adc = ApplicationDefaultCredentials::new().await.unwrap();
        let not_a_directory = adc.get_token().await;
        env::set_var("GOOGLE_ACCESS_TOKEN", "env-token");
        let explicit = adc.get_token().await;
        env::set_var("PATH", path);
        reset_env();

        for (token, was_asked) in missing {
            assert_eq!(token.unwrap(), "other-account");
            assert!(was_asked);
        }
        let error = format!("{:#}", unreadable.unwrap_err());
        assert!(error.contains("application_default_credentials.json"), "{error}");
        assert!(not_a_directory.is_err());
        assert!(!asked.exists(), "the gcloud CLI was asked");
        assert_eq!(explicit.unwrap(), "env-token");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_to_a_missing_file_does_not_switch_the_account() {
        use std::os::unix::fs::symlink;

        let _guard = ENV_LOCK.lock().await;
        reset_env();
        let directory = tempfile::tempdir().unwrap();
        let asked = write_signed_in_gcloud(directory.path());
        // Links to a volume that is not mounted, as the file or as its directory.
        let volume = directory.path().join("unmounted");
        let file = directory.path().join("application_default_credentials.json");
        symlink(volume.join("key.json"), file).unwrap();
        let link = directory.path().join("link");
        symlink(volume, &link).unwrap();

        let path = env::var_os("PATH").unwrap_or_default();
        env::set_var("PATH", directory.path());
        let mut results = Vec::new();
        for configuration in [directory.path(), &link, &link.join("gcloud")] {
            results.push(adc_token_with(configuration).await);
        }
        env::set_var("PATH", path);
        reset_env();

        for result in results {
            let error = format!("{:#}", result.unwrap_err());
            assert!(error.contains("Failed to read credential file"), "{error}");
        }
        assert!(!asked.exists(), "the gcloud CLI was asked");
    }

    /// Run `test` with a pipe that nobody writes to, and stop its runtime.
    #[cfg(unix)]
    fn with_a_silent_pipe<T, F>(test: impl FnOnce(std::path::PathBuf) -> F + Send + 'static) -> T
    where
        T: Send + 'static,
        F: Future<Output = T>,
    {
        let (done, result) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let runtime =
                tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            let result = runtime.block_on(async {
                let _guard = ENV_LOCK.lock().await;
                reset_env();
                let directory = tempfile::tempdir().unwrap();
                let pipe = directory.path().join("application_default_credentials.json");
                assert!(Command::new("mkfifo").arg(&pipe).status().await.unwrap().success());
                let result = test(pipe).await;
                reset_env();
                result
            });
            // This waits for all blocking work of the runtime.
            drop(runtime);
            done.send(result).unwrap();
        });
        result.recv_timeout(Duration::from_secs(20)).expect("a call or the runtime hangs")
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_in_place_of_the_gcloud_file_holds_up_nobody() {
        let (error, explicit) = with_a_silent_pipe(|pipe| async move {
            env::set_var("CLOUDSDK_CONFIG", pipe.parent().unwrap());
            let adc = ApplicationDefaultCredentials::new().await.unwrap();
            let error = format!("{:#}", adc.get_token().await.unwrap_err());
            env::set_var("GOOGLE_ACCESS_TOKEN", "env-token");
            let adc = ApplicationDefaultCredentials::new().await.unwrap();
            (error, adc.get_token().await.unwrap())
        });
        assert!(error.contains("not a regular file"), "{error}");
        assert_eq!(explicit, "env-token");
    }

    #[cfg(unix)]
    #[test]
    fn a_named_file_that_does_not_answer_is_an_error() {
        let errors = with_a_silent_pipe(|pipe| async move {
            // Time jumps to the next deadline.
            tokio::time::pause();
            let file = CredentialFileAuth::from_file(&pipe).await.err().unwrap();
            let key = ServiceAccountAuth::from_file(&pipe).await.err().unwrap();
            [file, key].map(|error| format!("{error:#}"))
        });
        for error in errors {
            assert!(error.contains("no answer within 30 seconds"), "{error}");
        }
    }

    #[tokio::test]
    #[allow(clippy::significant_drop_tightening)]
    async fn a_failed_renewal_keeps_the_quota_project() {
        let _guard = ENV_LOCK.lock().await;
        reset_env();
        let mut server = mockito::Server::new_async().await;
        let reply = r#"{"access_token":"file-token","token_type":"Bearer","expires_in":60}"#;
        let first = server.mock("POST", "/token").with_body(reply).create_async().await;
        let directory = tempfile::tempdir().unwrap();
        let file = serde_json::json!({
            "type": "authorized_user", "client_id": "id", "client_secret": "secret",
            "refresh_token": "refresh", "quota_project_id": "billing-project",
            "token_uri": format!("{}/token", server.url()),
        });
        let path = directory.path().join("application_default_credentials.json");
        std::fs::write(path, file.to_string()).unwrap();
        env::set_var("CLOUDSDK_CONFIG", directory.path());
        let adc = from_env().await.unwrap();
        assert_eq!(adc.get_token().await.unwrap(), "file-token");
        first.assert_async().await;

        let failed = server.mock("POST", "/token").with_status(503).create_async().await;
        assert_eq!(adc.get_token().await.unwrap(), "file-token");
        failed.assert_async().await;
        assert_eq!(adc.quota_project().await.as_deref(), Some("billing-project"));
        reset_env();
    }

    #[cfg(unix)]
    #[tokio::test]
    #[allow(clippy::significant_drop_tightening)]
    async fn empty_variables_count_as_unset() {
        let _guard = ENV_LOCK.lock().await;
        reset_env();
        let mut server = mockito::Server::new_async().await;
        let reply = r#"{"access_token":"file-token","token_type":"Bearer","expires_in":60}"#;
        let refresh = server.mock("POST", "/token").with_body(reply).create_async().await;
        let home = tempfile::tempdir().unwrap();
        let directory = home.path().join(".config/gcloud");
        std::fs::create_dir_all(&directory).unwrap();
        let file = serde_json::json!({
            "type": "authorized_user", "client_id": "id", "client_secret": "secret",
            "refresh_token": "refresh", "quota_project_id": "",
            "token_uri": format!("{}/token", server.url()),
        });
        let path = directory.join("application_default_credentials.json");
        std::fs::write(path, file.to_string()).unwrap();
        env::set_var("CLOUDSDK_CONFIG", "");
        env::set_var("GOOGLE_ACCESS_TOKEN", "");
        let previous = env::var_os("HOME").unwrap_or_default();
        env::set_var("HOME", home.path());
        let adc = ApplicationDefaultCredentials::new().await.unwrap();
        env::set_var("HOME", previous);
        assert_eq!(adc.get_token().await.unwrap(), "file-token");
        assert_eq!(adc.quota_project().await, None);
        refresh.assert_async().await;
        reset_env();
    }

    #[tokio::test]
    #[allow(clippy::significant_drop_tightening)]
    async fn adc_uses_the_file_that_gcloud_wrote() {
        let _guard = ENV_LOCK.lock().await;
        reset_env();
        let mut server = mockito::Server::new_async().await;
        let refresh = server
            .mock("POST", "/token")
            .with_body(r#"{"access_token":"file-token","token_type":"Bearer","expires_in":3599}"#)
            .create_async()
            .await;
        let directory = tempfile::tempdir().unwrap();
        let file = serde_json::json!({
            "type": "authorized_user",
            "client_id": "id",
            "client_secret": "secret",
            "refresh_token": "refresh",
            "quota_project_id": "billing-project",
            "token_uri": format!("{}/token", server.url()),
        });
        let path = directory.path().join("application_default_credentials.json");
        std::fs::write(path, file.to_string()).unwrap();
        env::set_var("CLOUDSDK_CONFIG", directory.path());

        let adc = from_env().await.unwrap();
        let tokens = futures_util::future::join_all((0..5).map(|_| adc.get_token())).await;
        assert!(tokens.iter().all(|token| token.as_ref().unwrap() == "file-token"));
        assert_eq!(adc.quota_project().await.as_deref(), Some("billing-project"));

        // A token from the environment does not belong to the file's project.
        env::set_var("GOOGLE_ACCESS_TOKEN", "env-token");
        let adc = from_env().await.unwrap();
        assert_eq!(adc.get_token().await.unwrap(), "env-token");
        assert_eq!(adc.quota_project().await, None);
        refresh.assert_async().await;

        // Another source could belong to another account.
        env::remove_var("GOOGLE_ACCESS_TOKEN");
        let path = directory.path().join("application_default_credentials.json");
        std::fs::write(path, r#"{"type": "gdch_service_account"}"#).unwrap();
        let error = from_env().await.unwrap().get_token().await.unwrap_err();
        assert!(format!("{error:#}").contains("gdch_service_account is not supported"));
        reset_env();
    }

    #[tokio::test]
    #[allow(clippy::significant_drop_tightening)]
    async fn service_account_auth_uses_token_uri_and_caches() {
        let _guard = ENV_LOCK.lock().await;
        reset_env();

        let mut server = mockito::Server::new_async().await;
        let token_path = "/token";
        let token_mock = server
            .mock("POST", token_path)
            .match_body(Matcher::Regex("grant_type".into()))
            .expect(1)
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"access_token":"svc-token","token_type":"Bearer","expires_in":400}"#)
            .create();

        let private_key = generate_private_key_pem();
        let key = ServiceAccountKey {
            key_type: "test_service_account".to_string(),
            project_id: "demo".to_string(),
            private_key_id: "key".to_string(),
            private_key,
            client_email: "svc@example.com".to_string(),
            client_id: "client".to_string(),
            auth_uri: "https://example.invalid/auth".to_string(),
            token_uri: format!("{}{}", server.url(), token_path),
            auth_provider_x509_cert_url: String::new(),
            client_x509_cert_url: String::new(),
            universe_domain: None,
        };

        let key_json =
            serde_json::to_string(&key).expect("serialize test service account key to JSON");

        let auth = ServiceAccountAuth::from_json(&key_json).await.unwrap();
        let jwt = auth.generate_jwt().expect("sign service account assertion");
        let header = jsonwebtoken::decode_header(jwt).expect("decode service account JWT header");
        assert_eq!(header.alg, Algorithm::RS256);

        let first = auth.get_token().await.unwrap();
        let second = auth.get_token().await.unwrap();

        assert_eq!(first, "svc-token");
        assert_eq!(second, "svc-token");
        token_mock.assert();
    }
}
