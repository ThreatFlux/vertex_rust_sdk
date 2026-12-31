use std::fs;
use std::path::PathBuf;

use threatflux_vertex_rust_sdk::get_model_info;

fn manifest_path(file: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(file)
}

#[test]
fn readme_links_current_coverage_and_uses_configured_model() {
    let readme = fs::read_to_string(manifest_path("README.md")).expect("README should be readable");

    assert!(
        readme.contains("docs/api-coverage.md"),
        "README should link to the current API coverage contract"
    );
    assert!(
        readme.contains("let model = config.model.clone();"),
        "Quickstart should use the configured model instead of a static provider default"
    );
    assert!(
        !readme.contains("gemini-2.0-flash-001"),
        "README should no longer reference the retired gemini-2.0-flash-001 model"
    );
    assert!(
        !readme.contains("GcpAuthProvider"),
        "README authentication examples should use exported public types"
    );
}

#[test]
fn model_info_includes_gemini_3_1_family() {
    // Gemini 3.1 Pro
    let pro = get_model_info("gemini-3.1-pro").expect("gemini-3.1-pro should be in model_info");
    assert_eq!(pro.canonical_id, "publishers/google/models/gemini-3.1-pro");
    assert_eq!(pro.context_window_tokens, Some(2_000_000));

    // Gemini 3.1 Flash
    let flash =
        get_model_info("gemini-3.1-flash").expect("gemini-3.1-flash should be in model_info");
    assert_eq!(flash.canonical_id, "publishers/google/models/gemini-3.1-flash");

    // Gemini 3.1 Flash Lite
    let lite = get_model_info("gemini-3.1-flash-lite")
        .expect("gemini-3.1-flash-lite should be in model_info");
    assert_eq!(lite.canonical_id, "publishers/google/models/gemini-3.1-flash-lite");
}

#[test]
fn model_info_includes_embedding_model() {
    let info = get_model_info("gemini-embedding-001")
        .expect("gemini-embedding-001 should be in model_info");
    assert_eq!(info.canonical_id, "publishers/google/models/gemini-embedding-001");
    assert!(info.max_output_tokens.is_none(), "embedding model should not have max_output_tokens");
}

#[test]
fn embeddings_api_types_are_exported() {
    // Verify the public re-exports compile and are usable.
    let req = threatflux_vertex_rust_sdk::EmbeddingRequest::new("hello");
    assert_eq!(req.instances.len(), 1);

    let batch = threatflux_vertex_rust_sdk::EmbeddingRequest::batch(vec!["a".into(), "b".into()]);
    assert_eq!(batch.instances.len(), 2);
}

#[test]
fn examples_do_not_use_retired_models() {
    let mut folders = vec![manifest_path("examples")];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("examples should be readable") {
            let path = entry.expect("example should be readable").path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let source = fs::read_to_string(&path).expect("example should be text");
            for retired in ["gemini-1.", "gemini-2.0", "gemini-2.5-"] {
                assert!(!source.contains(retired), "{} uses {retired}", path.display());
            }
        }
    }
}
