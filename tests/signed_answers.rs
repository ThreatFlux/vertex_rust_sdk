//! Commands print the answer of a model that signs its text parts.

use assert_cmd::Command;
use mockito::{Matcher, Server};
use serde_json::{json, Value};

fn signed_answer() -> Value {
    json!([
        {"text": "Adding the numbers.", "thought": true},
        {"text": "The sum is 42.", "thoughtSignature": "c2ln"}
    ])
}

fn run(binary: &str, args: &[&str], parts: &Value) -> String {
    let mut server = Server::new();
    let model = json!({"name": "publishers/google/models/sample"});
    let content = json!({"role": "model", "parts": parts});
    let answer = json!({"candidates": [{"finishReason": "STOP", "content": content}]});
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
    let output = run("vertex-test", &["test-default-model"], &signed_answer());
    assert!(output.contains("The sum is 42."), "{output}");
    assert!(!output.contains("Adding the numbers."), "{output}");
}

#[test]
fn the_code_execution_summary_counts_a_signed_answer_as_text() {
    let output = run("vertex", &["code-exec", "Add 40 and 2"], &signed_answer());
    assert!(output.contains("2: Text - 14 chars"), "{output}");
    assert!(output.contains("1: Other part type"), "{output}");
}

#[test]
fn the_code_execution_summary_names_signed_and_unsigned_code() {
    let code = json!({"language": "PYTHON", "code": "print(40 + 2)"});
    let result = json!({"outcome": "OUTCOME_OK", "output": "42"});
    let parts = json!([
        {"executableCode": code},
        {"codeExecutionResult": result},
        {"executableCode": code, "thoughtSignature": "c2ln"},
        {"codeExecutionResult": result, "thoughtSignature": "c2ln"}
    ]);
    let output = run("vertex", &["code-exec", "Add 40 and 2"], &parts);
    for line in [
        "1: ExecutableCode - Python",
        "2: CodeExecutionResult - Ok",
        "3: ExecutableCode - Python",
        "4: CodeExecutionResult - Ok",
    ] {
        assert!(output.contains(line), "{line} is not in:\n{output}");
    }
}
