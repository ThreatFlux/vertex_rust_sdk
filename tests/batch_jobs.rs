//! Batch prediction job requests and replies, as the Vertex AI reference shows them.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

mod common;

use common::{client, get, post, TestAuth};
use mockito::{Matcher, Server, ServerGuard};
use serde_json::json;
use threatflux_vertex_rust_sdk::{
    config::Config, BatchInputConfig, BatchOutputConfig, BatchPredictionJob, BigQueryDestination,
    JobState, ListJobsRequest, MultimodalDatasetDestination, VertexClient,
};

const GLOBAL: &str = "projects/test-project/locations/global/batchPredictionJobs";
const REGIONAL: &str = "projects/test-project/locations/us-central1/batchPredictionJobs";

fn job(model: &str) -> BatchPredictionJob {
    BatchPredictionJob::new(
        "my-batch",
        model,
        BatchInputConfig::gcs(["gs://bucket/requests.jsonl"]),
        BatchOutputConfig::gcs("gs://bucket/answers"),
    )
}

async fn client_in(server: &ServerGuard, region: &str) -> VertexClient {
    let config = Config {
        project_id: "test-project".into(),
        region: region.into(),
        base_url_override: Some(server.url()),
        max_retries: 3,
        ..Config::default()
    };
    VertexClient::with_config_and_auth_provider(config, Box::new(TestAuth)).await.unwrap()
}

fn finished_job(name: &str) -> serde_json::Value {
    json!({
        "name": name, "displayName": "my-batch",
        "model": "publishers/google/models/gemini-3.8-flash",
        "outputInfo": {"gcsOutputDirectory": "gs://bucket/answers/prediction-model-2026-12-29T10:00:00.123456Z"},
        "state": "JOB_STATE_PARTIALLY_SUCCEEDED",
        "partialFailures": [{"code": 5, "message": "File not found", "details": [{"@type": "type.googleapis.com/google.rpc.ErrorInfo"}]}],
        "completionStats": {"successfulCount": "9007199254740993", "failedCount": "2", "incompleteCount": "-1"},
        "createTime": "2026-12-29T10:00:00.123456Z", "startTime": "2026-12-29T10:05:00Z",
        "endTime": "2026-12-29T11:00:00Z", "updateTime": "2026-12-29T11:00:00Z",
        "aFieldOfTheFuture": {"kept": false}
    })
}

#[tokio::test]
async fn a_job_runs_where_its_model_is_served_and_is_read_by_name() {
    let mut server = Server::new_async().await;
    let name = format!("{GLOBAL}/3982");
    let input =
        json!({"instancesFormat": "jsonl", "gcsSource": {"uris": ["gs://bucket/requests.jsonl"]}});
    let output = json!({"predictionsFormat": "jsonl", "gcsDestination": {"outputUriPrefix": "gs://bucket/answers"}});
    let create = post(
        &mut server,
        &format!("/v1/{GLOBAL}"),
        json!({
            "displayName": "my-batch",
            "model": "publishers/google/models/gemini-3.8-flash",
            "inputConfig": input, "outputConfig": output,
            "labels": {"team": "search"},
            "serviceAccount": "batch@test-project.iam.gserviceaccount.com",
            "encryptionSpec": {"kmsKeyName": "projects/p/locations/l/keyRings/r/cryptoKeys/k"}
        }),
        &json!({
            "name": name, "displayName": "my-batch",
            "model": "publishers/google/models/gemini-3.8-flash",
            "inputConfig": input, "outputConfig": output,
            "state": "JOB_STATE_PENDING",
            "createTime": "2026-12-29T10:00:00.123456Z", "updateTime": "2026-12-29T10:00:00.123456Z",
            "modelVersionId": "1"
        }),
    )
    .await;
    let read = get(&mut server, &format!("/v1/{name}"), &finished_job(&name)).await;

    let client = client(&server).await;
    let request = job("gemini-3.8-flash")
        .with_label("team", "search")
        .with_service_account("batch@test-project.iam.gserviceaccount.com")
        .with_kms_key("projects/p/locations/l/keyRings/r/cryptoKeys/k");
    let created = client.batch_jobs().create(&request).await.unwrap();
    assert_eq!(created.state, JobState::Pending);
    assert!(!created.state.is_finished());

    let done = client.batch_jobs().get(created.name.as_deref().unwrap()).await.unwrap();
    assert!(done.state.is_finished());
    assert_eq!(done.partial_failures[0].message, "File not found");
    let stats = done.completion_stats.unwrap();
    assert_eq!(stats.successful_count, 9_007_199_254_740_993);
    assert_eq!((stats.failed_count, stats.incomplete_count), (2, -1));
    let directory = done.output_info.unwrap().gcs_output_directory.unwrap();
    assert!(directory.starts_with("gs://bucket/answers/prediction-model-"));
    create.assert_async().await;
    read.assert_async().await;
}

#[tokio::test]
async fn claude_jobs_need_a_single_region() {
    let mut server = Server::new_async().await;
    let body = json!({
        "displayName": "my-batch",
        "model": "publishers/anthropic/models/claude-sonnet-5",
        "inputConfig": {"instancesFormat": "bigquery", "bigquerySource": {"inputUri": "bq://p.d.requests"}},
        "outputConfig": {"predictionsFormat": "bigquery", "bigqueryDestination": {"outputUri": "bq://p.d.answers"}}
    });
    let regional =
        post(&mut server, &format!("/v1/{REGIONAL}"), body.clone(), &json!({"name": "1"})).await;
    let chosen = post(
        &mut server,
        "/v1/projects/test-project/locations/europe-west1/batchPredictionJobs",
        body,
        &json!({"name": "2"}),
    )
    .await;
    let job = BatchPredictionJob::new(
        "my-batch",
        "claude-sonnet-5",
        BatchInputConfig::bigquery("bq://p.d.requests"),
        BatchOutputConfig::bigquery("bq://p.d.answers"),
    );

    let default = client(&server).await;
    default.batch_jobs().create(&job).await.unwrap();
    let refused = server
        .mock("POST", Matcher::Regex("/locations/(global|us|eu)/batchPredictionJobs$".into()))
        .expect(0)
        .create_async()
        .await;
    for location in ["global", "us", "EU"] {
        let error = default.batch_jobs().create_in(location, &job).await.unwrap_err();
        assert!(error.to_string().contains("single region"), "{location}: {error}");
    }
    for region in ["global", "us", "eu"] {
        let client = client_in(&server, region).await;
        let error = client.batch_jobs().create(&job).await.unwrap_err();
        assert!(error.to_string().contains("create_in"), "{region}: {error}");
        if region == "global" {
            client.batch_jobs().create_in("europe-west1", &job).await.unwrap();
        }
    }
    for mock in [regional, chosen, refused] {
        mock.assert_async().await;
    }
}

#[tokio::test]
async fn a_job_does_not_leave_the_location_that_somebody_chose() {
    let mut server = Server::new_async().await;
    let any = server.mock("POST", Matcher::Any).expect(0).create_async().await;
    let config = Config {
        project_id: "test-project".into(),
        base_url_override: Some(server.url()),
        publisher_locations: [("Anthropic".to_string(), "eu".to_string())].into(),
        ..Config::default()
    };
    let auth = Box::new(TestAuth);
    let in_eu = VertexClient::with_config_and_auth_provider(config, auth).await.unwrap();
    let error = in_eu.batch_jobs().create(&job("claude-sonnet-5")).await.unwrap_err();
    assert!(error.to_string().contains("not eu"), "{error}");

    let client = client(&server).await;
    let claude = "projects/test-project/locations/eu/publishers/anthropic/models/claude-sonnet-5";
    let error = client.batch_jobs().create(&job(claude)).await.unwrap_err();
    assert!(error.to_string().contains("not eu"), "{error}");
    let gemini = "projects/test-project/locations/europe-west4/publishers/google/models/gemini-9";
    let error = client.batch_jobs().create_in("us-central1", &job(gemini)).await.unwrap_err();
    assert!(error.to_string().contains("europe-west4"), "{error}");
    // The request leaves out the project, so the service could not check a number.
    for other in ["other", "987654321"] {
        let job = job(&gemini.replace("test-project", other));
        let jobs = client.batch_jobs();
        for result in [jobs.create(&job).await, jobs.create_in("europe-west4", &job).await] {
            let error = result.unwrap_err();
            assert!(error.to_string().contains(&format!("names {other}")), "{error}");
        }
    }
    any.assert_async().await;
}

#[tokio::test]
async fn a_tuned_model_runs_in_its_own_location() {
    let mut server = Server::new_async().await;
    let model = "projects/987654/locations/europe-west4/models/42@2";
    let create = server
        .mock("POST", "/v1/projects/test-project/locations/europe-west4/batchPredictionJobs")
        .match_body(Matcher::PartialJson(json!({"model": model})))
        .with_body("{}")
        .create_async()
        .await;
    let client = client(&server).await;
    client.batch_jobs().create(&job(model)).await.unwrap();
    // An endpoint serves live requests. A batch job wants the model itself.
    for refused in [
        "projects/987654/locations/europe-west4/endpoints/42",
        "projects/987654/locations/europe-west4/models/42?x=1",
        "projects/other-project/locations/europe-west4/models/42",
        "",
    ] {
        let job = job(refused);
        assert!(client.batch_jobs().create(&job).await.is_err(), "{refused}");
        assert!(client.batch_jobs().create_in("europe-west4", &job).await.is_err(), "{refused}");
    }
    create.assert_async().await;
}

#[tokio::test]
async fn a_failed_create_is_not_repeated() {
    let mut server = Server::new_async().await;
    let create = server
        .mock("POST", format!("/v1/{GLOBAL}").as_str())
        .with_status(503)
        .with_body(r#"{"error": {"code": 503, "message": "Try later", "status": "UNAVAILABLE"}}"#)
        .expect(1)
        .create_async()
        .await;
    let client = client_in(&server, "us-central1").await;
    let error = client.batch_jobs().create(&job("gemini-3.8-flash")).await.unwrap_err();
    assert!(error.to_string().contains("Try later"), "{error}");
    create.assert_async().await;
}

#[tokio::test]
async fn jobs_are_listed_cancelled_and_deleted() {
    let mut server = Server::new_async().await;
    let list = server
        .mock("GET", format!("/v1/{REGIONAL}").as_str())
        .match_query(Matcher::Exact(
            "pageSize=5&pageToken=a%2Bb%3D%26c&filter=state%3D%22JOB_STATE_SUCCEEDED%22".into(),
        ))
        .with_body(
            json!({"batchPredictionJobs": [{"name": "1", "state": "JOB_STATE_SUCCEEDED"}], "nextPageToken": "more"})
                .to_string(),
        )
        .create_async()
        .await;
    let empty = get(&mut server, &format!("/v1/{GLOBAL}"), &json!({})).await;
    let cancel = post(&mut server, &format!("/v1/{GLOBAL}/7:cancel"), json!({}), &json!({})).await;
    let delete = server
        .mock("DELETE", format!("/v1/{REGIONAL}/7").as_str())
        .match_header("authorization", "Bearer test-token")
        .with_body(json!({"name": "projects/1/locations/us-central1/operations/9", "done": true, "response": {}}).to_string())
        .create_async()
        .await;
    let refused = server
        .mock("DELETE", format!("/v1/{REGIONAL}/8").as_str())
        .with_body(json!({"name": "operations/10", "done": true, "error": {"code": 9, "message": "Still running"}}).to_string())
        .create_async()
        .await;

    let client = client(&server).await;
    let jobs = client.batch_jobs();
    let request = ListJobsRequest::new()
        .with_page_size(5)
        .with_page_token("a+b=&c")
        .with_filter(r#"state="JOB_STATE_SUCCEEDED""#);
    let page = jobs.list(&request).await.unwrap();
    assert_eq!(page.batch_prediction_jobs[0].state, JobState::Succeeded);
    assert_eq!(page.next_page_token.as_deref(), Some("more"));
    let page = jobs.list_in("global", &ListJobsRequest::new()).await.unwrap();
    assert!(page.batch_prediction_jobs.is_empty());
    jobs.cancel(&format!("{GLOBAL}/7")).await.unwrap();
    jobs.delete("7").await.unwrap();
    let error = jobs.delete("8").await.unwrap_err();
    assert!(error.to_string().contains("Still running"), "{error}");
    for name in ["projects/p/locations/l/tuningJobs/1", "../7", "7?force=true", "7:cancel"] {
        assert!(jobs.cancel(name).await.is_err(), "{name}");
        assert!(jobs.delete(name).await.is_err(), "{name}");
    }
    for mock in [list, empty, cancel, delete, refused] {
        mock.assert_async().await;
    }
}

#[test]
fn datasets_are_read_and_written() {
    let dataset = "projects/p/locations/us-central1/datasets/1";
    assert_eq!(
        serde_json::to_value(BatchInputConfig::multimodal_dataset(dataset)).unwrap(),
        json!({"instancesFormat": "vertex-dataset", "vertexMultimodalDatasetSource": {"datasetName": dataset}})
    );
    let destination = MultimodalDatasetDestination {
        display_name: Some("answers".into()),
        bigquery_destination: Some(BigQueryDestination { output_uri: "bq://p.d.t".into() }),
    };
    assert_eq!(
        serde_json::to_value(BatchOutputConfig::multimodal_dataset(destination)).unwrap(),
        json!({"predictionsFormat": "vertex-dataset", "vertexMultimodalDatasetDestination": {
            "displayName": "answers", "bigqueryDestination": {"outputUri": "bq://p.d.t"}
        }})
    );
}
