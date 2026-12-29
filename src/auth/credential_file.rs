//! Google Cloud credential files of every type that needs no local helper.

use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use async_trait::async_trait;
use reqwest::{Client, RequestBuilder, Url};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::fs;
use tokio::sync::RwLock;

use super::{
    http_client, AuthProvider, CachedToken, ServiceAccountAuth, TokenCache, TokenResponse,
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
    Refresh { grant: RefreshGrant, rotated: RwLock<Option<String>> },
    External(Box<ExternalAccount>),
}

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
    url: Option<String>,
    #[serde(default)]
    headers: HashMap<String, String>,
    #[serde(default)]
    format: SourceFormat,
    environment_id: Option<Value>,
    executable: Option<Value>,
    certificate: Option<Value>,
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
    /// type or its token source is not supported, or when it sends tokens to
    /// an address without HTTPS.
    pub async fn from_json(json: &str) -> Result<Self> {
        let file: Value = serde_json::from_str(json).context("Credential file is not JSON")?;
        let quota_project = env_quota_project()
            .or_else(|| file["quota_project_id"].as_str().map(ToString::to_string));

        let (source, impersonation) = if file["type"] == "impersonated_service_account" {
            let Some(source_file) = file.get("source_credentials") else {
                bail!("Impersonated credentials have no source_credentials");
            };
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
                CachedToken { access_token, expires_at }
            }
            Source::Refresh { grant, rotated } => self.refresh_grant(grant, rotated).await?,
            Source::External(federation) => self.exchange_subject_token(federation).await?,
        };
        match &self.impersonation {
            Some(impersonation) => self.impersonate(impersonation, &token.access_token).await,
            None => Ok(token),
        }
    }

    async fn refresh_grant(
        &self,
        grant: &RefreshGrant,
        rotated: &RwLock<Option<String>>,
    ) -> Result<CachedToken> {
        let refresh_token =
            rotated.read().await.clone().unwrap_or_else(|| grant.refresh_token.clone());
        let mut form =
            vec![("grant_type", "refresh_token"), ("refresh_token", refresh_token.as_str())];
        let mut request = self.client.post(&grant.token_url);
        if grant.basic_auth {
            request = request.basic_auth(&grant.client_id, Some(&grant.client_secret));
        } else {
            form.push(("client_id", &grant.client_id));
            form.push(("client_secret", &grant.client_secret));
        }
        let mut response: TokenResponse = send(request.form(&form), "Token refresh").await?;
        if let Some(refresh_token) = response.refresh_token.take() {
            *rotated.write().await = Some(refresh_token);
        }
        response.into_cached()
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
            fs::read_to_string(path)
                .await
                .with_context(|| format!("Failed to read subject token {}", path.display()))?
        } else if let Some(url) = &source.url {
            let mut request = self.client.get(url);
            for (name, value) in &source.headers {
                request = request.header(name, value);
            }
            let response = request.send().await.context("Subject token request failed")?;
            let status = response.status();
            ensure!(status.is_success(), "Subject token request failed with HTTP {status}");
            response.text().await?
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
        Ok(CachedToken { access_token: token.access_token, expires_at: token.expire_time })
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
        Some("authorized_user") => {
            let grant: RefreshGrant = parse(file)?;
            require_https(&grant.token_url)?;
            Source::Refresh { grant, rotated: RwLock::new(None) }
        }
        Some("external_account_authorized_user") => {
            let grant = RefreshGrant { basic_auth: true, ..parse(file)? };
            require_https(&grant.token_url)?;
            Source::Refresh { grant, rotated: RwLock::new(None) }
        }
        Some("external_account") => {
            let account: ExternalAccount = parse(file)?;
            require_https(&account.token_url)?;
            let source = &account.credential_source;
            for (unsupported, kind) in [
                (&source.environment_id, "AWS"),
                (&source.executable, "executable"),
                (&source.certificate, "certificate"),
            ] {
                ensure!(unsupported.is_none(), "{kind} credential sources are not supported");
            }
            if let Some(url) = &source.url {
                require_private_source(url)?;
            }
            ensure!(
                source.file.is_some() || source.url.is_some(),
                "Credential source has no file or URL"
            );
            let impersonation = file
                .get("service_account_impersonation_url")
                .is_some_and(|url| !url.is_null())
                .then(|| parse(file))
                .transpose()?;
            return Ok((Source::External(Box::new(account)), impersonation));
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

fn parse<T: DeserializeOwned>(file: &Value) -> Result<T> {
    T::deserialize(file).context("Failed to parse credential file")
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

async fn send<T: DeserializeOwned>(request: RequestBuilder, action: &str) -> Result<T> {
    let response = request.send().await.with_context(|| format!("{action} failed"))?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await?;
        bail!("{action} failed with HTTP {status}: {body}");
    }
    response.json().await.with_context(|| format!("{action} returned an unexpected reply"))
}

pub(super) fn env_quota_project() -> Option<String> {
    env::var("GOOGLE_CLOUD_QUOTA_PROJECT").ok().filter(|project| !project.is_empty())
}

/// Where gcloud stores application default credentials.
pub(super) fn well_known_file() -> Option<PathBuf> {
    let directory = env::var_os("CLOUDSDK_CONFIG").map(PathBuf::from).or_else(|| {
        if cfg!(windows) {
            env::var_os("APPDATA").map(|data| PathBuf::from(data).join("gcloud"))
        } else {
            env::var_os("HOME").map(|home| PathBuf::from(home).join(".config/gcloud"))
        }
    })?;
    Some(directory.join("application_default_credentials.json"))
}
