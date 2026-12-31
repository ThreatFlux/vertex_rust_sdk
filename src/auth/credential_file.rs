//! Google Cloud credential files of every type that needs no local helper.

use std::collections::HashMap;
use std::env;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use anyhow::{anyhow, bail, ensure, Context, Result};
use async_trait::async_trait;
use reqwest::{Client, RequestBuilder, Response, Url};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::fs;
use tokio::sync::{oneshot, Mutex};

use super::{
    http_client, in_time, AuthProvider, CachedToken, ServiceAccountAuth, TokenCache, TokenResponse,
    CLOUD_PLATFORM_SCOPE,
};
use crate::Timestamp;

/// Signs in with a Google Cloud credential file.
///
/// Reads the files that `GOOGLE_APPLICATION_CREDENTIALS` can name:
///
/// - `authorized_user`, which `gcloud auth application-default login` writes
/// - `service_account`, a service account key
/// - `impersonated_service_account`, which the `--impersonate-service-account`
///   option of that command writes
/// - `external_account`, workload or workforce identity federation with a
///   subject token from a file or a URL
/// - `external_account_authorized_user`, a workforce user who signed in with
///   gcloud
///
/// Federation from AWS, from an executable, or with a certificate is not
/// supported. A federation file names the addresses that receive tokens, so
/// load only files from a source you trust.
pub struct CredentialFileAuth {
    client: Client,
    source: Source,
    impersonation: Option<Impersonation>,
    quota_project: Option<String>,
    token: TokenCache,
}

enum Source {
    ServiceAccount(Box<ServiceAccountAuth>),
    Refresh { grant: RefreshGrant, rotated: Rotated },
    External(Box<ExternalAccount>),
}

/// The refresh token that replaced the one in the file.
type Rotated = Arc<Mutex<Option<String>>>;

/// A refresh token of a Google user or of a federated workforce user.
#[derive(Deserialize)]
struct RefreshGrant {
    client_id: String,
    client_secret: String,
    refresh_token: String,
    #[serde(alias = "token_uri", default = "google_token_url")]
    token_url: String,
    /// Federated sign-ins send the client credentials in a header.
    #[serde(skip)]
    basic_auth: bool,
}

fn google_token_url() -> String {
    "https://oauth2.googleapis.com/token".to_string()
}

#[derive(Deserialize)]
struct ExternalAccount {
    audience: String,
    subject_token_type: String,
    token_url: String,
    credential_source: CredentialSource,
    client_id: Option<String>,
    client_secret: Option<String>,
    workforce_pool_user_project: Option<String>,
}

#[derive(Default, Deserialize)]
struct CredentialSource {
    file: Option<PathBuf>,
    #[serde(skip)]
    file_read: DetachedRead,
    url: Option<String>,
    #[serde(default)]
    headers: HashMap<String, String>,
    #[serde(default)]
    format: SourceFormat,
    environment_id: Option<Value>,
    executable: Option<Value>,
    certificate: Option<Value>,
}

/// Reads a file outside the async runtime.
///
/// Nothing can stop a read from a volume that does not answer. Here it holds up
/// neither the callers nor the shutdown of the runtime, and there is only one.
#[derive(Default)]
struct DetachedRead {
    /// The read that goes on after its caller gave up.
    pending: Mutex<Option<oneshot::Receiver<io::Result<String>>>>,
}

impl DetachedRead {
    async fn run(
        &self,
        read: impl FnOnce() -> io::Result<String> + Send + 'static,
    ) -> io::Result<String> {
        let mut pending = self.pending.lock().await;
        if let Some(earlier) = pending.as_mut() {
            // What it read may be out of date by now.
            let _ = earlier.await;
            *pending = None;
        }
        let (sender, receiver) = oneshot::channel();
        thread::Builder::new().spawn(move || sender.send(read()))?;
        let result = pending.insert(receiver).await;
        *pending = None;
        drop(pending);
        result.unwrap_or_else(|_| Err(io::Error::other("the read stopped")))
    }
}

/// Read a file, but no pipe or device, which can wait for ever.
fn read_regular_file(path: &Path) -> io::Result<String> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file"));
    }
    std::fs::read_to_string(path)
}

#[derive(Default, Deserialize)]
struct SourceFormat {
    #[serde(rename = "type")]
    kind: Option<String>,
    subject_token_field_name: Option<String>,
}

#[derive(Deserialize)]
struct Impersonation {
    #[serde(rename = "service_account_impersonation_url")]
    url: String,
    #[serde(default)]
    delegates: Vec<String>,
    #[serde(default, rename = "service_account_impersonation")]
    options: ImpersonationOptions,
}

#[derive(Default, Deserialize)]
struct ImpersonationOptions {
    token_lifetime_seconds: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImpersonatedToken {
    access_token: String,
    expire_time: Timestamp,
}

impl CredentialFileAuth {
    /// Read a credential file.
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be read, or as
    /// [`Self::from_json`] does.
    pub async fn from_file(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let json = fs::read_to_string(path)
            .await
            .with_context(|| format!("Failed to read credential file {}", path.display()))?;
        Self::from_json(&json)
            .await
            .with_context(|| format!("Failed to load credential file {}", path.display()))
    }

    /// Read the content of a credential file.
    ///
    /// # Errors
    ///
    /// Returns an error when the content is not a credential file, when its
    /// type or its token source is not supported, when it sends tokens to an
    /// address without HTTPS, or when it is for a cloud other than Google Cloud.
    pub async fn from_json(json: &str) -> Result<Self> {
        let file: Value = serde_json::from_str(json).context("Credential file is not JSON")?;
        check_universe(file["universe_domain"].as_str())?;
        let file_quota_project = file["quota_project_id"].as_str().filter(|id| !id.is_empty());
        let quota_project =
            env_quota_project().or_else(|| file_quota_project.map(ToString::to_string));

        let (source, impersonation) = if file["type"] == "impersonated_service_account" {
            let Some(source_file) = file.get("source_credentials") else {
                bail!("Impersonated credentials have no source_credentials");
            };
            check_universe(source_file["universe_domain"].as_str())?;
            let (source, None) = read_source(source_file).await? else {
                bail!("Impersonation through another impersonated account is not supported");
            };
            (source, Some(parse(&file)?))
        } else {
            read_source(&file).await?
        };
        if let Some(impersonation) = &impersonation {
            require_https(&impersonation.url)?;
        }
        Ok(Self {
            client: http_client()?,
            source,
            impersonation,
            quota_project,
            token: TokenCache::default(),
        })
    }

    pub(super) async fn fetch_token(&self) -> Result<CachedToken> {
        let token = match &self.source {
            Source::ServiceAccount(account) => {
                let access_token = account.get_token().await?;
                // The key's own provider caches the token and knows its expiry.
                let expires_at = account.expires_at().await.context("No token available")?;
                CachedToken::new(access_token, expires_at)?
            }
            Source::Refresh { grant, rotated } => self.refresh_grant(grant, rotated).await?,
            Source::External(federation) => self.exchange_subject_token(federation).await?,
        };
        match &self.impersonation {
            Some(impersonation) => self.impersonate(impersonation, &token.access_token).await,
            None => Ok(token),
        }
    }

    // The guard moves into the task, which holds it until it has the reply.
    #[allow(clippy::significant_drop_tightening)]
    async fn refresh_grant(&self, grant: &RefreshGrant, rotated: &Rotated) -> Result<CachedToken> {
        let mut rotated = Arc::clone(rotated).lock_owned().await;
        let refresh_token = rotated.clone().unwrap_or_else(|| grant.refresh_token.clone());
        let mut form =
            vec![("grant_type", "refresh_token"), ("refresh_token", refresh_token.as_str())];
        let mut request = self.client.post(&grant.token_url);
        if grant.basic_auth {
            request = request.basic_auth(&grant.client_id, Some(&grant.client_secret));
        } else {
            form.push(("client_id", &grant.client_id));
            form.push(("client_secret", &grant.client_secret));
        }
        let request = request.form(&form);
        // The service may accept a refresh token only once. Its reply is kept
        // even when the caller stops waiting, for example after a timeout.
        let renewal = tokio::spawn(async move {
            let mut response: TokenResponse = send(request, "Token refresh").await?;
            let refresh_token = response.refresh_token.take();
            if let Some(refresh_token) = refresh_token.filter(|token| !token.trim().is_empty()) {
                *rotated = Some(refresh_token);
            }
            drop(rotated);
            response.into_cached()
        });
        renewal.await.context("Token refresh stopped")?
    }

    /// Trade the identity provider's token for a Google one.
    async fn exchange_subject_token(&self, federation: &ExternalAccount) -> Result<CachedToken> {
        let subject_token = self.subject_token(&federation.credential_source).await?;
        let mut form = vec![
            ("grant_type", "urn:ietf:params:oauth:grant-type:token-exchange".to_string()),
            ("audience", federation.audience.clone()),
            ("scope", CLOUD_PLATFORM_SCOPE.to_string()),
            ("requested_token_type", "urn:ietf:params:oauth:token-type:access_token".to_string()),
            ("subject_token", subject_token),
            ("subject_token_type", federation.subject_token_type.clone()),
        ];
        let mut request = self.client.post(&federation.token_url);
        if let Some(client_id) = &federation.client_id {
            request = request.basic_auth(client_id, federation.client_secret.as_ref());
        } else if let Some(project) = &federation.workforce_pool_user_project {
            // The service expects this value to be percent-encoded JSON.
            let options = json!({"userProject": project}).to_string();
            form.push((
                "options",
                url::form_urlencoded::byte_serialize(options.as_bytes()).collect(),
            ));
        }
        send::<TokenResponse>(request.form(&form), "Token exchange").await?.into_cached()
    }

    async fn subject_token(&self, source: &CredentialSource) -> Result<String> {
        let content = if let Some(path) = &source.file {
            let file = path.clone();
            in_time(source.file_read.run(move || read_regular_file(&file)))
                .await
                .with_context(|| format!("Failed to read subject token {}", path.display()))?
        } else if let Some(url) = &source.url {
            let mut request = self.client.get(url);
            for (name, value) in &source.headers {
                request = request.header(name, value);
            }
            let response = request
                .send()
                .await
                .map_err(reqwest::Error::without_url)
                .context("Subject token request failed")?;
            let status = response.status();
            ensure!(status.is_success(), "Subject token request failed with HTTP {status}");
            response
                .text()
                .await
                .map_err(reqwest::Error::without_url)
                .context("Subject token request did not finish its reply")?
        } else {
            bail!("Credential source has no file or URL");
        };

        let token = match &source.format.subject_token_field_name {
            Some(field) if source.format.kind.as_deref() == Some("json") => {
                let content: Value =
                    serde_json::from_str(&content).context("Subject token source is not JSON")?;
                content[field].as_str().unwrap_or_default().to_string()
            }
            _ => content.trim().to_string(),
        };
        ensure!(!token.is_empty(), "Credential source holds no subject token");
        Ok(token)
    }

    async fn impersonate(
        &self,
        impersonation: &Impersonation,
        source_token: &str,
    ) -> Result<CachedToken> {
        let lifetime = impersonation.options.token_lifetime_seconds.unwrap_or(3600);
        let request = self.client.post(&impersonation.url).bearer_auth(source_token).json(&json!({
            "delegates": impersonation.delegates,
            "scope": [CLOUD_PLATFORM_SCOPE],
            "lifetime": format!("{lifetime}s"),
        }));
        let token: ImpersonatedToken = send(request, "Service account impersonation").await?;
        CachedToken::new(token.access_token, token.expire_time)
    }
}

#[async_trait]
impl AuthProvider for CredentialFileAuth {
    async fn get_token(&self) -> Result<String> {
        self.refresh_if_needed().await?;
        self.token.get().await
    }

    async fn refresh_if_needed(&self) -> Result<()> {
        self.token.renew(self.fetch_token()).await
    }

    async fn quota_project(&self) -> Option<String> {
        self.quota_project.clone()
    }
}

async fn read_source(file: &Value) -> Result<(Source, Option<Impersonation>)> {
    let source = match file["type"].as_str() {
        Some("authorized_user") => read_grant(file, false)?,
        Some("external_account_authorized_user") => read_grant(file, true)?,
        Some("external_account") => {
            let impersonation = file
                .get("service_account_impersonation_url")
                .is_some_and(|url| !url.is_null())
                .then(|| parse(file))
                .transpose()?;
            return Ok((read_federation(file)?, impersonation));
        }
        // Accept any other file that holds a complete key, as before.
        Some(kind) if kind == "service_account" || file.get("private_key").is_some() => {
            let account = ServiceAccountAuth::from_json(&file.to_string()).await?;
            Source::ServiceAccount(Box::new(account))
        }
        Some(kind) => bail!("Credential type {kind} is not supported"),
        None => bail!("Credential file has no type"),
    };
    Ok((source, None))
}

fn read_grant(file: &Value, basic_auth: bool) -> Result<Source> {
    let grant = RefreshGrant { basic_auth, ..parse(file)? };
    require_https(&grant.token_url)?;
    Ok(Source::Refresh { grant, rotated: Rotated::default() })
}

fn read_federation(file: &Value) -> Result<Source> {
    let federation: ExternalAccount = parse(file)?;
    require_https(&federation.token_url)?;
    let source = &federation.credential_source;
    for (unsupported, kind) in [
        (&source.environment_id, "AWS"),
        (&source.executable, "executable"),
        (&source.certificate, "certificate"),
    ] {
        ensure!(unsupported.is_none(), "{kind} credential sources are not supported");
    }
    // With a wrong format, the whole file would go out as the token.
    match (source.format.kind.as_deref(), &source.format.subject_token_field_name) {
        (None | Some("text"), None) | (Some("json"), Some(_)) => {}
        (Some("json"), None) => bail!("A JSON credential source needs subject_token_field_name"),
        (None | Some("text"), Some(_)) => {
            bail!("subject_token_field_name needs a credential source of the format json")
        }
        (Some(kind), _) => bail!("Credential source format {kind} is not supported"),
    }
    match (&source.file, &source.url) {
        (Some(_), None) => {}
        (None, Some(url)) => require_private_source(url)?,
        (None, None) => bail!("Credential source has no file or URL"),
        // One of them may be left over and stand for another identity.
        (Some(_), Some(_)) => bail!("Credential source has both a file and a URL"),
    }
    Ok(Source::External(Box::new(federation)))
}

fn parse<T: DeserializeOwned>(file: &Value) -> Result<T> {
    T::deserialize(file).map_err(|error| parse_error("credential file", &error))
}

/// Why a file cannot be parsed. The parser quotes a value of the wrong type,
/// which can be a secret in the wrong place.
pub(super) fn parse_error(file: &str, error: &serde_json::Error) -> anyhow::Error {
    let reason = error.to_string();
    if error.is_data() && !reason.starts_with("missing field") {
        anyhow!("Failed to parse {file}: a field has the wrong type")
    } else {
        anyhow!("Failed to parse {file}: {reason}")
    }
}

/// Credentials of another cloud must not go to Google's addresses.
pub(super) fn check_universe(domain: Option<&str>) -> Result<()> {
    match domain {
        None | Some("" | "googleapis.com") => Ok(()),
        Some(domain) => bail!("Credentials for {domain} are not supported"),
    }
}

/// Credentials go to these addresses, so only this machine may skip HTTPS.
pub(super) fn require_https(url: &str) -> Result<()> {
    let url = Url::parse(url).context("Invalid URL in credential file")?;
    ensure!(url.scheme() == "https" || is_loopback(&url), "Credential file URL must use HTTPS");
    Ok(())
}

/// The headers and the reply of a subject token request are secret, too.
///
/// Azure's metadata server, which Google documents as a source, has no HTTPS.
/// Its link-local address is never routed beyond the host.
fn require_private_source(url: &str) -> Result<()> {
    let parsed = Url::parse(url).context("Invalid URL in credential file")?;
    let is_metadata_server = matches!(
        parsed.host(),
        Some(url::Host::Ipv4(address)) if address.is_link_local()
    );
    if is_metadata_server {
        Ok(())
    } else {
        require_https(url)
    }
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(name)) => name == "localhost",
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

/// Send a sign-in request.
///
/// Errors end up in logs, so they never repeat the body of a reply or the
/// address, whose query can hold a signature.
pub(super) async fn send<T: DeserializeOwned>(request: RequestBuilder, action: &str) -> Result<T> {
    let response = request
        .send()
        .await
        .map_err(reqwest::Error::without_url)
        .with_context(|| format!("{action} failed"))?;
    let status = response.status();
    if status.is_success() {
        return read_reply(response, action).await;
    }
    let reply: OAuthError = response.json().await.unwrap_or_default();
    match reply.known_code() {
        Some(code) => bail!("{action} failed with HTTP {status}: {code}"),
        None => bail!("{action} failed with HTTP {status}"),
    }
}

pub(super) async fn read_reply<T: DeserializeOwned>(response: Response, action: &str) -> Result<T> {
    let body = response
        .bytes()
        .await
        .map_err(reqwest::Error::without_url)
        .with_context(|| format!("{action} did not finish its reply"))?;
    // The parser's own message can quote the body.
    serde_json::from_slice(&body).map_err(|_| anyhow!("{action} returned an unexpected reply"))
}

#[derive(Default, Deserialize)]
struct OAuthError {
    #[serde(default)]
    error: Value,
}

impl OAuthError {
    /// The error code, if it is one that the OAuth standards define.
    fn known_code(&self) -> Option<&'static str> {
        let code = self.error.as_str()?;
        [
            "invalid_request",
            "invalid_client",
            "invalid_grant",
            "unauthorized_client",
            "unsupported_grant_type",
            "invalid_scope",
            "invalid_target",
        ]
        .into_iter()
        .find(|known| *known == code)
    }
}

pub(super) fn env_quota_project() -> Option<String> {
    env::var("GOOGLE_CLOUD_QUOTA_PROJECT").ok().filter(|project| !project.is_empty())
}

/// Where gcloud stores application default credentials.
pub(super) fn well_known_file() -> Option<PathBuf> {
    // gcloud treats an empty variable as unset, too.
    let configured = env::var_os("CLOUDSDK_CONFIG").filter(|directory| !directory.is_empty());
    let directory = configured.map(PathBuf::from).or_else(|| {
        if cfg!(windows) {
            env::var_os("APPDATA").map(|data| PathBuf::from(data).join("gcloud"))
        } else {
            // Service users can have `/dev/null` as home, which holds no files.
            env::home_dir()
                .filter(|home| home.metadata().map_or(true, |home| home.is_dir()))
                .map(|home| home.join(".config/gcloud"))
        }
    })?;
    Some(directory.join("application_default_credentials.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn a_read_that_never_ends_holds_up_nobody() {
        const LIMIT: Duration = Duration::from_secs(10);
        let (release, released) = mpsc::channel::<()>();
        let (done, finished) = mpsc::channel();
        thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            let file = DetachedRead::default();
            let reads = Arc::new(AtomicU32::new(0));
            let count = |reads: &Arc<AtomicU32>| {
                let reads = Arc::clone(reads);
                move || Ok(format!("read {}", reads.fetch_add(1, Ordering::SeqCst) + 1))
            };
            runtime.block_on(async {
                let stalled = count(&reads);
                let stalled = move || {
                    let content = stalled();
                    let _ = released.recv();
                    content
                };
                let short = Duration::from_millis(50);
                assert!(tokio::time::timeout(short, file.run(stalled)).await.is_err());
                for _ in 0..3 {
                    let next = file.run(count(&reads));
                    assert!(tokio::time::timeout(short, next).await.is_err());
                }
                assert_eq!(reads.load(Ordering::SeqCst), 1, "more than one read waits");
                // Once the volume answers again, the file is read anew.
                release.send(()).unwrap();
                assert_eq!(file.run(count(&reads)).await.unwrap(), "read 2");

                let forever = || {
                    thread::sleep(6 * LIMIT);
                    Ok(String::new())
                };
                assert!(tokio::time::timeout(short, file.run(forever)).await.is_err());
            });
            drop(runtime);
            done.send(()).unwrap();
        });
        finished.recv_timeout(LIMIT).expect("a failed check, or a runtime that cannot stop");
    }
}
