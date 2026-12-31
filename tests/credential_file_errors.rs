//! Credential files that the SDK refuses, and what it says about them.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

use mockito::Server;
use serde_json::{json, Value};
use threatflux_vertex_rust_sdk::CredentialFileAuth;

async fn load(file: &Value) -> anyhow::Result<CredentialFileAuth> {
    CredentialFileAuth::from_json(&file.to_string()).await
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
            json!({"type": "test_account", "private_key": "private-marker", "project_id": 1}),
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

/// Such as the pipe of a process substitution in a shell.
#[cfg(unix)]
#[tokio::test]
async fn a_credential_file_can_be_a_pipe() {
    let directory = tempfile::tempdir().unwrap();
    let pipe = directory.path().join("credentials");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    let writer = pipe.clone();
    let file = json!({"type": "authorized_user", "client_id": "id", "client_secret": "secret",
                      "refresh_token": "refresh"});
    std::thread::spawn(move || std::fs::write(writer, file.to_string()).unwrap());
    CredentialFileAuth::from_file(&pipe).await.unwrap();
}

/// Nobody writes to the pipe, so a read would never end.
#[cfg(unix)]
#[test]
fn a_pipe_as_the_subject_token_file_is_an_error() {
    use std::{process::Command, sync::mpsc, thread, time::Duration};
    use threatflux_vertex_rust_sdk::AuthProvider;

    let directory = tempfile::tempdir().unwrap();
    let pipe = directory.path().join("token");
    assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    let (done, errors) = mpsc::channel();
    thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let results = runtime.block_on(async {
            let file = external("https://sts.googleapis.com/v1/token", &json!({"file": pipe}));
            let auth = load(&file).await.unwrap();
            let mut results = Vec::new();
            for _ in 0..3 {
                results.push(format!("{:#}", auth.get_token().await.unwrap_err()));
            }
            results
        });
        // This waits for all blocking work of the runtime.
        drop(runtime);
        done.send(results).unwrap();
    });
    let errors = errors.recv_timeout(Duration::from_secs(10)).expect("a call or the runtime hangs");
    for error in errors {
        assert!(error.contains("Failed to read subject token"), "{error}");
        assert!(error.contains("not a regular file"), "{error}");
    }
}
