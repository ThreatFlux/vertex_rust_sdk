//! What a failed sign-in leaves in errors and logs. Alone in its file, because
//! tracing decides once per process whether anybody listens.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

use mockito::{Mock, Server, ServerGuard};
use serde_json::json;
use std::fmt;
use std::sync::{Arc, Mutex};
use threatflux_vertex_rust_sdk::{AuthProvider, CredentialFileAuth};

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
