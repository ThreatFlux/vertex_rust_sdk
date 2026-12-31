//! Sign-in with each type of Google Cloud credential file.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

use jiff::{SignedDuration, Timestamp};
use mockito::{Matcher, Mock, Server, ServerGuard};
use serde_json::{json, Value};
use threatflux_vertex_rust_sdk::config::Config;
use threatflux_vertex_rust_sdk::{AuthProvider, CredentialFileAuth, VertexClient};

const IMPERSONATE: &str =
    "/v1/projects/-/serviceAccounts/caller@demo.iam.gserviceaccount.com:generateAccessToken";

fn field(name: &str, value: &str) -> Matcher {
    Matcher::UrlEncoded(name.into(), value.into())
}

async fn token_endpoint(server: &mut ServerGuard, body: Vec<Matcher>, reply: &Value) -> Mock {
    server
        .mock("POST", "/token")
        .match_body(Matcher::AllOf(body))
        .with_body(reply.to_string())
        .create_async()
        .await
}

async fn load(file: &Value) -> anyhow::Result<CredentialFileAuth> {
    CredentialFileAuth::from_json(&file.to_string()).await
}

fn authorized_user(server: &ServerGuard) -> Value {
    json!({
        "type": "authorized_user",
        "account": "",
        "client_id": "client",
        "client_secret": "client-secret",
        "refresh_token": "refresh",
        "quota_project_id": "billing-project",
        "universe_domain": "googleapis.com",
        "token_uri": format!("{}/token", server.url()),
    })
}

fn user_grant() -> Vec<Matcher> {
    vec![
        field("grant_type", "refresh_token"),
        field("refresh_token", "refresh"),
        field("client_id", "client"),
        field("client_secret", "client-secret"),
    ]
}

fn token(value: &str) -> Value {
    json!({
        "access_token": value,
        "issued_token_type": "urn:ietf:params:oauth:token-type:access_token",
        "token_type": "Bearer",
        "expires_in": 3599,
    })
}

async fn impersonation(server: &mut ServerGuard, source: &str, request: Value) -> Mock {
    server
        .mock("POST", IMPERSONATE)
        .match_header("authorization", format!("Bearer {source}").as_str())
        .match_body(Matcher::Json(request))
        .with_body(r#"{"accessToken": "impersonated", "expireTime": "2999-01-01T00:00:00Z"}"#)
        .create_async()
        .await
}

#[tokio::test]
async fn user_credentials_refresh_once_and_name_the_quota_project() {
    let mut server = Server::new_async().await;
    let refresh = token_endpoint(&mut server, user_grant(), &token("user-token")).await;
    let call = server
        .mock("GET", "/v1/projects/test-project/locations/us-central1/cachedContents")
        .match_header("authorization", "Bearer user-token")
        .match_header("x-goog-user-project", "billing-project")
        .with_body("{}")
        .expect(2)
        .create_async()
        .await;

    let auth = load(&authorized_user(&server)).await.unwrap();
    let config = Config {
        project_id: "test-project".into(),
        base_url_override: Some(server.url()),
        ..Config::default()
    };
    let client = VertexClient::with_config_and_auth_provider(config, Box::new(auth)).await.unwrap();
    for _ in 0..2 {
        client.cache().list_caches(None, None).await.unwrap();
    }
    refresh.assert_async().await;
    call.assert_async().await;
}

#[tokio::test]
async fn impersonated_credentials_use_the_source_credentials() {
    let mut server = Server::new_async().await;
    let refresh = token_endpoint(&mut server, user_grant(), &token("user-token")).await;
    let request = json!({
        "delegates": ["projects/-/serviceAccounts/hop@demo.iam.gserviceaccount.com"],
        "scope": ["https://www.googleapis.com/auth/cloud-platform"],
        "lifetime": "3600s",
    });
    let impersonate = impersonation(&mut server, "user-token", request).await;

    let auth = load(&json!({
        "type": "impersonated_service_account",
        "delegates": ["projects/-/serviceAccounts/hop@demo.iam.gserviceaccount.com"],
        "service_account_impersonation_url": format!("{}{IMPERSONATE}", server.url()),
        "source_credentials": authorized_user(&server),
    }))
    .await
    .unwrap();
    assert_eq!(auth.get_token().await.unwrap(), "impersonated");
    assert_eq!(auth.get_token().await.unwrap(), "impersonated");
    refresh.assert_async().await;
    impersonate.assert_async().await;
}

#[tokio::test]
async fn workload_identity_trades_the_subject_token() {
    let mut server = Server::new_async().await;
    let audience =
        "//iam.googleapis.com/projects/1/locations/global/workloadIdentityPools/p/providers/oidc";
    let subject = server
        .mock("GET", "/oidc?audience=vertex")
        .match_header("authorization", "bearer runner")
        .with_body(r#"{"count": 1, "value": "subject"}"#)
        .create_async()
        .await;
    let body = vec![
        field("grant_type", "urn:ietf:params:oauth:grant-type:token-exchange"),
        field("audience", audience),
        field("scope", "https://www.googleapis.com/auth/cloud-platform"),
        field("requested_token_type", "urn:ietf:params:oauth:token-type:access_token"),
        field("subject_token", "subject"),
        field("subject_token_type", "urn:ietf:params:oauth:token-type:jwt"),
    ];
    let exchange = token_endpoint(&mut server, body, &token("federated")).await;
    let request = json!({
        "delegates": [],
        "scope": ["https://www.googleapis.com/auth/cloud-platform"],
        "lifetime": "1200s",
    });
    let impersonate = impersonation(&mut server, "federated", request).await;

    let auth = load(&json!({
        "type": "external_account",
        "audience": audience,
        "subject_token_type": "urn:ietf:params:oauth:token-type:jwt",
        "token_url": format!("{}/token", server.url()),
        "service_account_impersonation_url": format!("{}{IMPERSONATE}", server.url()),
        "service_account_impersonation": {"token_lifetime_seconds": 1200},
        "credential_source": {
            "url": format!("{}/oidc?audience=vertex", server.url()),
            "headers": {"Authorization": "bearer runner"},
            "format": {"type": "json", "subject_token_field_name": "value"},
        },
    }))
    .await
    .unwrap();
    assert_eq!(auth.get_token().await.unwrap(), "impersonated");
    for mock in [subject, exchange, impersonate] {
        mock.assert_async().await;
    }
}

#[tokio::test]
async fn workforce_identity_reads_the_subject_token_from_a_file() {
    let mut server = Server::new_async().await;
    let body = vec![
        field("subject_token", "subject"),
        field("options", "%7B%22userProject%22%3A%22billing-project%22%7D"),
    ];
    let exchange = token_endpoint(&mut server, body, &token("federated")).await;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("token");
    std::fs::write(&path, "subject\n").unwrap();

    let auth = load(&json!({
        "type": "external_account",
        "audience": "//iam.googleapis.com/locations/global/workforcePools/p/providers/oidc",
        "subject_token_type": "urn:ietf:params:oauth:token-type:id_token",
        "token_url": format!("{}/token", server.url()),
        "workforce_pool_user_project": "billing-project",
        "credential_source": {"file": path},
    }))
    .await
    .unwrap();
    assert_eq!(auth.get_token().await.unwrap(), "federated");
    exchange.assert_async().await;
}

#[tokio::test]
async fn a_workforce_sign_in_keeps_the_new_refresh_token() {
    let mut server = Server::new_async().await;
    let mut mocks = Vec::new();
    for (old, new) in [("one", "two"), ("two", "three")] {
        let mock = server
            .mock("POST", "/token")
            .match_header("authorization", "Basic Y2xpZW50OmNsaWVudC1zZWNyZXQ=")
            .match_body(Matcher::Exact(format!("grant_type=refresh_token&refresh_token={old}")))
            // The short lifetime makes the next call refresh again.
            .with_body(
                json!({"access_token": format!("token-{old}"), "token_type": "Bearer",
                       "expires_in": 1, "refresh_token": new})
                .to_string(),
            )
            .create_async()
            .await;
        mocks.push(mock);
    }
    let auth = load(&json!({
        "type": "external_account_authorized_user",
        "audience": "//iam.googleapis.com/locations/global/workforcePools/p/providers/oidc",
        "client_id": "client",
        "client_secret": "client-secret",
        "refresh_token": "one",
        "token_url": format!("{}/token", server.url()),
        "token_info_url": "https://sts.googleapis.com/v1/introspect",
    }))
    .await
    .unwrap();
    assert_eq!(auth.get_token().await.unwrap(), "token-one");
    assert_eq!(auth.get_token().await.unwrap(), "token-two");
    for mock in mocks {
        mock.assert_async().await;
    }
}

#[tokio::test]
async fn a_new_refresh_token_survives_a_caller_that_stops_waiting() {
    let mut server = Server::new_async().await;
    let reply = |new: &str| {
        json!({"access_token": format!("before-{new}"), "token_type": "Bearer",
               "expires_in": 3600, "refresh_token": new})
        .to_string()
    };
    let slow = reply("two");
    let first = server
        .mock("POST", "/token")
        .match_body(field("refresh_token", "refresh"))
        .with_chunked_body(move |writer| {
            std::thread::sleep(std::time::Duration::from_millis(300));
            writer.write_all(slow.as_bytes())
        })
        .create_async()
        .await;
    let second = server
        .mock("POST", "/token")
        .match_body(field("refresh_token", "two"))
        .with_body(reply("three"))
        .create_async()
        .await;
    let auth = load(&authorized_user(&server)).await.unwrap();
    let impatient = std::time::Duration::from_millis(100);
    assert!(tokio::time::timeout(impatient, auth.get_token()).await.is_err());
    assert_eq!(auth.get_token().await.unwrap(), "before-three");
    first.assert_async().await;
    second.assert_async().await;
}

fn external(url: &str, source: &Value) -> Value {
    json!({
        "type": "external_account",
        "audience": "audience",
        "subject_token_type": "urn:ietf:params:aws:token-type:aws4_request",
        "token_url": url,
        "credential_source": source,
    })
}

#[tokio::test]
async fn files_that_would_send_credentials_astray_are_refused() {
    let sts = "https://sts.googleapis.com/v1/token";
    for (file, reason) in [
        (external(sts, &json!({"file": "/t", "format": {"type": "json"}})), "subject_token_field"),
        (external(sts, &json!({"file": "/t", "format": {"type": "JSON"}})), "format JSON is not"),
        (json!({"type": "authorized_user", "universe_domain": "example.com"}), "for example.com"),
        (
            json!({"type": "impersonated_service_account",
                   "source_credentials": {"universe_domain": "example.com"}}),
            "for example.com",
        ),
    ] {
        let error = load(&file).await.err().expect("the file is not usable");
        assert!(format!("{error:#}").contains(reason), "{error:#}");
    }
}

/// Without the JSON format, the whole reply of the source would be the token.
#[tokio::test]
async fn a_token_field_without_the_json_format_is_refused() {
    let mut server = Server::new_async().await;
    let source = server.mock("GET", "/subject").expect(0).create_async().await;
    let exchange = server.mock("POST", "/token").expect(0).create_async().await;
    for format in [
        json!({"subject_token_field_name": "value"}),
        json!({"type": "text", "subject_token_field_name": "value"}),
    ] {
        for place in [
            json!({"url": format!("{}/subject", server.url()), "format": format}),
            json!({"file": "/token", "format": format}),
        ] {
            let file = external(&format!("{}/token", server.url()), &place);
            let error = load(&file).await.err().expect("the file is not usable");
            assert!(format!("{error:#}").contains("of the format json"), "{error:#}");
        }
    }
    source.assert_async().await;
    exchange.assert_async().await;
}

/// The file could be left over from an earlier setup, with another identity.
#[tokio::test]
async fn a_source_with_a_file_and_a_url_is_refused() {
    let mut server = Server::new_async().await;
    let source = server.mock("GET", "/subject").expect(0).create_async().await;
    let exchange = server.mock("POST", "/token").expect(0).create_async().await;
    let url = format!("{}/subject", server.url());
    let old = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(old.path(), "old-identity").unwrap();
    // Reading the second file would give another error.
    for path in [old.path(), std::path::Path::new("/nonexistent/token")] {
        let place = json!({"file": path, "url": url, "headers": {"Authorization": "x"}});
        let file = external(&format!("{}/token", server.url()), &place);
        let error = load(&file).await.err().expect("the file is not usable");
        assert!(format!("{error:#}").contains("both a file and a URL"), "{error:#}");
    }
    source.assert_async().await;
    exchange.assert_async().await;
}

#[tokio::test]
async fn a_field_of_the_wrong_type_is_not_repeated() {
    let sts = "https://sts.googleapis.com/v1/token";
    for (file, reason) in [
        (external(sts, &json!("private-marker")), "a field has the wrong type"),
        (
            json!({"type": "service_account", "private_key": "private-marker", "project_id": 1}),
            "a field has the wrong type",
        ),
        (
            json!({"type": "authorized_user", "client_id": "private-marker"}),
            "missing field `client_secret`",
        ),
    ] {
        let error = load(&file).await.err().expect("the file is not usable");
        let error = format!("{error:#}\n{error:?}");
        assert!(error.contains(reason), "{error}");
        assert!(!error.contains("private-marker"), "{error}");
    }
}

#[tokio::test]
async fn unsupported_files_say_why() {
    let sts = "https://sts.googleapis.com/v1/token";
    for (file, reason) in [
        (external(sts, &json!({"environment_id": "aws1"})), "AWS credential sources"),
        (external(sts, &json!({"executable": {"command": "get"}})), "executable credential"),
        (external(sts, &json!({})), "no file or URL"),
        (
            external(
                sts,
                &json!({"url": "http://id.example.com/token", "headers": {"Authorization": "x"}}),
            ),
            "HTTPS",
        ),
        (external("http://sts.example.com/token", &json!({"file": "/token"})), "HTTPS"),
        (json!({"type": "gdch_service_account"}), "gdch_service_account is not supported"),
        (
            json!({"type": "test_service_account", "project_id": "p", "private_key_id": "k",
                   "private_key": "k", "client_email": "e", "client_id": "i", "auth_uri": "",
                   "token_uri": "http://sts.example.com/token",
                   "auth_provider_x509_cert_url": "", "client_x509_cert_url": ""}),
            "HTTPS",
        ),
        (json!({}), "no type"),
        (json!({"type": "impersonated_service_account"}), "no source_credentials"),
    ] {
        let error = load(&file).await.err().expect("the file is not usable");
        assert!(format!("{error:#}").contains(reason), "{error:#}");
    }
    // Azure's metadata server, which Google documents, has no HTTPS.
    let azure = json!({
        "url": "http://169.254.169.254/metadata/identity/oauth2/token?resource=vertex",
        "headers": {"Metadata": "True"},
        "format": {"type": "json", "subject_token_field_name": "access_token"},
    });
    assert!(load(&external(sts, &azure)).await.is_ok());

    let missing = CredentialFileAuth::from_file("/nonexistent/key.json").await.err().unwrap();
    assert!(format!("{missing:#}").contains("/nonexistent/key.json"));
}

#[tokio::test]
async fn concurrent_calls_share_one_refresh() {
    let mut server = Server::new_async().await;
    let refresh = token_endpoint(&mut server, user_grant(), &token("user-token")).await;
    let auth = load(&authorized_user(&server)).await.unwrap();
    let tokens = futures_util::future::join_all((0..5).map(|_| auth.get_token())).await;
    assert!(tokens.iter().all(|token| token.as_ref().is_ok_and(|token| token == "user-token")));
    refresh.assert_async().await;

    // The same goes for a token that is due for its next refresh at once.
    refresh.remove_async().await;
    let short = json!({"access_token": "short", "token_type": "Bearer", "expires_in": 60});
    let refresh = server
        .mock("POST", "/token")
        .with_chunked_body(move |writer| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            writer.write_all(short.to_string().as_bytes())
        })
        .expect(1)
        .create_async()
        .await;
    let auth = load(&authorized_user(&server)).await.unwrap();
    let tokens = futures_util::future::join_all((0..5).map(|_| auth.get_token())).await;
    assert!(tokens.iter().all(|token| token.as_ref().is_ok_and(|token| token == "short")));
    refresh.assert_async().await;
}

#[tokio::test]
async fn a_failed_sign_in_gives_its_reason() {
    let mut server = Server::new_async().await;
    let refresh = server
        .mock("POST", "/token")
        .with_status(400)
        .with_body(r#"{"error": "invalid_grant", "error_description": "Token has been revoked."}"#)
        .create_async()
        .await;
    let auth = load(&authorized_user(&server)).await.unwrap();
    let config = Config { project_id: "test-project".into(), ..Config::default() };
    let client = VertexClient::with_config_and_auth_provider(config, Box::new(auth)).await.unwrap();
    let error = client.cache().list_caches(None, None).await.unwrap_err();
    assert!(error.to_string().contains("invalid_grant"), "{error}");
    refresh.assert_async().await;
}

/// Replies of a token endpoint that hold no usable token, and why.
fn unusable_tokens() -> Vec<(Value, &'static str)> {
    let reply = |token: &str, seconds: i64| {
        json!({"access_token": token, "token_type": "Bearer", "expires_in": seconds,
               "refresh_token": " "})
    };
    vec![
        (reply("", 3599), "empty"),
        (reply(" \n", 3599), "empty"),
        (reply("two\nlines", 3599), "header"),
        (reply("late", 0), "expired"),
        (reply("late", -5), "expired"),
    ]
}

#[tokio::test]
async fn an_unusable_token_is_not_a_sign_in() {
    let mut server = Server::new_async().await;
    for (reply, reason) in unusable_tokens() {
        server.reset();
        let refresh = token_endpoint(&mut server, user_grant(), &reply).await;
        let auth = load(&authorized_user(&server)).await.unwrap();
        let error = auth.get_token().await.unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
        refresh.assert_async().await;
    }
}

#[tokio::test]
async fn an_unusable_token_does_not_replace_a_valid_one() {
    let mut server = Server::new_async().await;
    let short = json!({"access_token": "valid", "token_type": "Bearer", "expires_in": 60});
    let refresh = token_endpoint(&mut server, user_grant(), &short).await;
    let auth = load(&authorized_user(&server)).await.unwrap();
    assert_eq!(auth.get_token().await.unwrap(), "valid");
    refresh.assert_async().await;
    for (reply, reason) in unusable_tokens() {
        server.reset();
        let renewal = token_endpoint(&mut server, user_grant(), &reply).await;
        assert_eq!(auth.get_token().await.unwrap(), "valid", "{reason}");
        renewal.assert_async().await;
    }
    // The next good reply is taken as usual.
    server.reset();
    let renewal = token_endpoint(&mut server, user_grant(), &token("renewed")).await;
    assert_eq!(auth.get_token().await.unwrap(), "renewed");
    renewal.assert_async().await;
}

#[tokio::test]
async fn an_unusable_impersonated_token_does_not_replace_a_valid_one() {
    let mut server = Server::new_async().await;
    let auth = load(&json!({
        "type": "impersonated_service_account",
        "service_account_impersonation_url": format!("{}{IMPERSONATE}", server.url()),
        "source_credentials": authorized_user(&server),
    }))
    .await
    .unwrap();
    let far = "2999-01-01T00:00:00Z";
    let soon = (Timestamp::now() + SignedDuration::from_secs(60)).to_string();
    let past = "2020-01-01T00:00:00Z";
    for (reply, expire_time, expected) in [
        ("", far, Err("empty")),
        ("late", past, Err("expired")),
        ("valid", soon.as_str(), Ok("valid")),
        ("", far, Ok("valid")),
        ("late", past, Ok("valid")),
    ] {
        server.reset();
        token_endpoint(&mut server, user_grant(), &token("user-token")).await;
        let impersonate = server
            .mock("POST", IMPERSONATE)
            .with_body(json!({"accessToken": reply, "expireTime": expire_time}).to_string())
            .create_async()
            .await;
        match (auth.get_token().await, expected) {
            (Ok(token), Ok(expected)) => assert_eq!(token, expected),
            (Err(error), Err(reason)) => assert!(error.to_string().contains(reason), "{error}"),
            (result, expected) => panic!("{result:?} instead of {expected:?}"),
        }
        impersonate.assert_async().await;
    }
}

#[tokio::test]
async fn sign_in_does_not_follow_redirects() {
    let mut server = Server::new_async().await;
    let redirect = server
        .mock("POST", "/token")
        .with_status(307)
        .with_header("location", "/elsewhere")
        .create_async()
        .await;
    let elsewhere = server.mock("POST", "/elsewhere").expect(0).create_async().await;
    let auth = load(&authorized_user(&server)).await.unwrap();
    let error = auth.get_token().await.unwrap_err();
    assert!(error.to_string().contains("307"), "{error}");
    redirect.assert_async().await;
    elsewhere.assert_async().await;
}

#[tokio::test]
async fn subject_token_headers_do_not_follow_redirects() {
    let mut server = Server::new_async().await;
    let redirect = server
        .mock("GET", "/oidc")
        .match_header("x-secret", "runner")
        .with_status(302)
        .with_header("location", "/elsewhere")
        .create_async()
        .await;
    let elsewhere = server.mock("GET", "/elsewhere").expect(0).create_async().await;
    let auth = load(&json!({
        "type": "external_account",
        "audience": "audience",
        "subject_token_type": "urn:ietf:params:oauth:token-type:jwt",
        "token_url": format!("{}/token", server.url()),
        "credential_source": {
            "url": format!("{}/oidc", server.url()),
            "headers": {"X-Secret": "runner"},
        },
    }))
    .await
    .unwrap();
    assert!(auth.get_token().await.is_err());
    redirect.assert_async().await;
    elsewhere.assert_async().await;
}
