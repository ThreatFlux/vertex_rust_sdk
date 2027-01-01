//! What a failed sign-in leaves in errors and logs. Alone in their file, because
//! tracing decides once per process whether anybody listens. Every test here does.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

use mockito::{Mock, Server, ServerGuard};
use serde_json::json;
use std::fmt;
use std::sync::{Arc, Mutex};
use threatflux_vertex_rust_sdk::{AuthProvider, CredentialFileAuth};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Keeps the text of all warnings.
#[derive(Clone, Default)]
struct Warnings(Arc<Mutex<String>>);

impl tracing::field::Visit for Warnings {
    fn record_debug(&mut self, _: &tracing::field::Field, value: &dyn fmt::Debug) {
        use std::fmt::Write;
        writeln!(self.0.lock().unwrap(), "{value:?}").unwrap();
    }
}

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

async fn refuse(server: &mut ServerGuard) -> Mock {
    let body = r#"{"error": "private-marker", "error_description": "private-marker"}"#;
    server.mock("POST", "/token").with_status(503).with_body(body).create_async().await
}

#[tokio::test]
async fn a_failed_renewal_does_not_repeat_what_the_service_said() {
    let mut server = Server::new_async().await;
    let file = json!({
        "type": "authorized_user", "client_id": "id", "client_secret": "secret",
        "refresh_token": "refresh", "token_uri": format!("{}/token", server.url()),
    });
    let failure = refuse(&mut server).await;
    let warnings = Warnings::default();
    let _guard = tracing::subscriber::set_default(warnings.clone());

    let auth = CredentialFileAuth::from_json(&file.to_string()).await.unwrap();
    let error = format!("{:#}", auth.get_token().await.unwrap_err());
    assert!(error.contains("Token refresh failed with HTTP 503"), "{error}");
    assert!(!error.contains("private-marker"), "{error}");

    // With a token that is still valid, the failure becomes a warning.
    failure.remove_async().await;
    let reply = r#"{"access_token": "old", "token_type": "Bearer", "expires_in": 60}"#;
    let short = server.mock("POST", "/token").with_body(reply).create_async().await;
    assert_eq!(auth.get_token().await.unwrap(), "old");
    short.remove_async().await;
    let failure = refuse(&mut server).await;
    assert_eq!(auth.get_token().await.unwrap(), "old");
    let warnings = warnings.0.lock().unwrap().clone();
    assert!(warnings.contains("Token refresh failed with HTTP 503"), "{warnings}");
    assert!(!warnings.contains("private-marker"), "{warnings}");
    failure.assert_async().await;
}

const SUBJECT: &str = "HTTP/1.1 200 OK\r\nContent-Length: 7\r\nConnection: close\r\n\r\nsubject";
/// A reply that breaks off after a few bytes.
const BROKEN: &str = "HTTP/1.1 200 OK\r\nContent-Length: 99\r\n\r\n{";

/// Answers one connection with each reply, then refuses all others. The query of
/// its address is secret, as in a signed URL.
async fn signed_url(replies: &'static [&'static str]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for reply in replies {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = stream.read(&mut [0; 4096]).await.unwrap();
            stream.write_all(reply.as_bytes()).await.unwrap();
            // Closing with unread data would reset the connection.
            let _ = stream.shutdown().await;
            let _ = stream.read_to_end(&mut Vec::new()).await;
        }
    });
    format!("http://{address}/private-marker?signature=private-marker")
}

fn federated(token_url: &str, source: &str) -> String {
    json!({
        "type": "external_account", "audience": "audience", "subject_token_type": "jwt",
        "token_url": token_url, "credential_source": {"url": source},
    })
    .to_string()
}

#[tokio::test]
async fn a_broken_connection_does_not_repeat_the_address() {
    let warnings = Warnings::default();
    let _guard = tracing::subscriber::set_default(warnings.clone());
    let mut server = Server::new_async().await;
    let reply = r#"{"access_token": "old", "token_type": "Bearer", "expires_in": 60}"#;
    let _token = server.mock("POST", "/token").with_body(reply).create_async().await;
    let token_url = format!("{}/token", server.url());

    // The first sign-in works. The renewals meet a reply that breaks off, a
    // connection that closes without one, and a port that nobody listens on.
    let source = signed_url(&[SUBJECT, BROKEN, ""]).await;
    let auth = CredentialFileAuth::from_json(&federated(&token_url, &source)).await.unwrap();
    for _ in 0..4 {
        assert_eq!(auth.get_token().await.unwrap(), "old");
    }
    let warnings = warnings.0.lock().unwrap().clone();
    assert!(warnings.contains("Subject token request did not finish its reply"), "{warnings}");
    assert_eq!(warnings.matches("Subject token request failed").count(), 2, "{warnings}");
    assert!(!warnings.contains("private-marker"), "{warnings}");

    // Without a valid token, the same failures are errors.
    let subject_errors = federated(&token_url, &signed_url(&[BROKEN, ""]).await);
    let token_errors = json!({
        "type": "authorized_user", "client_id": "id", "client_secret": "secret",
        "refresh_token": "refresh", "token_uri": signed_url(&[BROKEN, ""]).await,
    });
    for file in [subject_errors, token_errors.to_string()] {
        let auth = CredentialFileAuth::from_json(&file).await.unwrap();
        for reason in ["did not finish its reply", "failed", "failed"] {
            let error = auth.get_token().await.unwrap_err();
            let error = format!("{error:#}\n{error:?}");
            assert!(error.contains(reason), "{error}");
            assert!(!error.contains("private-marker"), "{error}");
        }
    }
}
