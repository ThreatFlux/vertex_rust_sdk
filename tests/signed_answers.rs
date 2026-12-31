//! Commands print the answer of a model that signs its text parts.

use assert_cmd::Command;
use mockito::{Matcher, Server};
use serde_json::json;

fn run(binary: &str, args: &[&str]) -> String {
    let mut server = Server::new();
    let model = json!({"name": "publishers/google/models/sample"});
    let answer = json!({"candidates": [{"finishReason": "STOP", "content": {"role": "model", "parts": [
        {"text": "Adding the numbers.", "thought": true},
        {"text": "The sum is 42.", "thoughtSignature": "c2ln"}
    ]}}]});
    server.mock("GET", Matcher::Any).with_body(model.to_string()).create();
    server.mock("POST", Matcher::Any).with_body(answer.to_string()).create();

    #[allow(deprecated)]
    let output = Command::cargo_bin(binary)
        .unwrap()
        .args(args)
        .env("VERTEX_BASE_URL", server.url())
        .env("VERTEX_PROJECT_ID", "demo")
        .env("VERTEX_REGION", "us-central1")
        .env("GOOGLE_ACCESS_TOKEN", "token")
        .output()
        .unwrap();
    drop(server);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn the_default_model_test_prints_a_signed_answer() {
    let output = run("vertex-test", &["test-default-model"]);
    assert!(output.contains("The sum is 42."), "{output}");
    assert!(!output.contains("Adding the numbers."), "{output}");
}

#[test]
fn the_code_execution_summary_counts_a_signed_answer_as_text() {
    let output = run("vertex", &["code-exec", "Add 40 and 2"]);
    assert!(output.contains("2: Text - 14 chars"), "{output}");
    assert!(output.contains("1: Other part type"), "{output}");
}
