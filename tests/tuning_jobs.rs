//! Tuning job requests and replies, as the Vertex AI reference shows them.
#![allow(clippy::significant_drop_tightening, reason = "The mock server must outlive its requests")]

mod common;

use common::{client, get, post, TestAuth};
use mockito::{Matcher, Server};
use serde_json::json;
use threatflux_vertex_rust_sdk::{
    config::Config, AdapterSize, GenerateContentRequest, JobState, ListJobsRequest, PreTunedModel,
    PreferenceOptimizationHyperParameters, PreferenceOptimizationSpec, SupervisedHyperParameters,
    SupervisedTuningSpec, TuningJob, VertexClient, VertexError,
};

const PARENT: &str = "projects/test-project/locations/us-central1";

fn supervised_spec() -> serde_json::Value {
    json!({
        "trainingDatasetUri": "gs://bucket/train.jsonl",
        "validationDatasetUri": "gs://bucket/validate.jsonl",
        "hyperParameters": {"epochCount": 4, "learningRateMultiplier": 0.5, "adapterSize": "ADAPTER_SIZE_FOUR"},
        "exportLastCheckpointOnly": false
    })
}

fn supervised_job() -> TuningJob {
    let spec = SupervisedTuningSpec::new("gs://bucket/train.jsonl")
        .with_validation_dataset("gs://bucket/validate.jsonl")
        .with_last_checkpoint_only(false)
        .with_hyper_parameters(SupervisedHyperParameters {
            epoch_count: Some(4),
            learning_rate_multiplier: Some(0.5),
            adapter_size: Some(AdapterSize::Four),
        });
    TuningJob::new("gemini-3.8-flash")
        .with_supervised_tuning(spec)
        .with_tuned_model_display_name("reviews")
        .with_description("Sorts reviews")
        .with_label("team", "search")
        .with_service_account("tuner@test-project.iam.gserviceaccount.com")
        .with_kms_key("projects/p/locations/l/keyRings/r/cryptoKeys/k")
}

fn finished_job(name: &str, endpoint: &str) -> serde_json::Value {
    json!({
        "name": name, "baseModel": "gemini-3.8-flash",
        "supervisedTuningSpec": {
            "trainingDatasetUri": "gs://bucket/train.jsonl",
            "hyperParameters": {"epochCount": "4", "adapterSize": "ADAPTER_SIZE_SIXTY_FOUR"}
        },
        "state": "JOB_STATE_SUCCEEDED",
        "startTime": "2026-12-29T10:05:00Z", "endTime": "2026-12-29T11:00:00Z",
        "experiment": format!("{PARENT}/metadataStores/default/contexts/tuning-experiment-1"),
        "tunedModel": {
            "model": "projects/987654/locations/us-central1/models/77@1",
            "endpoint": endpoint,
            "checkpoints": [
                {"checkpointId": "1", "epoch": "1", "step": "10", "endpoint": "projects/987654/locations/us-central1/endpoints/41"},
                {"checkpointId": "2", "epoch": "2", "step": "20", "endpoint": endpoint}
            ]
        }
    })
}

fn preference_spec() -> PreferenceOptimizationSpec {
    PreferenceOptimizationSpec::new("gs://bucket/pairs.jsonl")
        .with_validation_dataset("gs://bucket/more.jsonl")
        .with_last_checkpoint_only(true)
        .with_hyper_parameters(PreferenceOptimizationHyperParameters {
            epoch_count: Some(2),
            beta: Some(0.1),
            ..PreferenceOptimizationHyperParameters::default()
        })
}

#[tokio::test]
async fn a_supervised_job_leads_to_a_model_that_answers() {
    let mut server = Server::new_async().await;
    let name = format!("{PARENT}/tuningJobs/555");
    let endpoint = "projects/987654/locations/us-central1/endpoints/42";
    let create = post(
        &mut server,
        &format!("/v1/{PARENT}/tuningJobs"),
        json!({
            "baseModel": "gemini-3.8-flash",
            "supervisedTuningSpec": supervised_spec(),
            "tunedModelDisplayName": "reviews",
            "description": "Sorts reviews",
            "labels": {"team": "search"},
            "serviceAccount": "tuner@test-project.iam.gserviceaccount.com",
            "encryptionSpec": {"kmsKeyName": "projects/p/locations/l/keyRings/r/cryptoKeys/k"}
        }),
        &json!({
            "name": name, "createTime": "2026-12-29T10:00:00.123456Z", "updateTime": "2026-12-29T10:00:00.123456Z",
            "baseModel": "gemini-3.8-flash", "tunedModelDisplayName": "reviews",
            "supervisedTuningSpec": {"trainingDatasetUri": "gs://bucket/train.jsonl"},
            "state": "JOB_STATE_PENDING"
        }),
    )
    .await;
    let read = get(&mut server, &format!("/v1/{name}"), &finished_job(&name, endpoint)).await;
    let generate = server
        .mock("POST", format!("/v1/{endpoint}:generateContent").as_str())
        .with_body(json!({"candidates": [{"content": {"role": "model", "parts": [{"text": "Positive"}]}}]}).to_string())
        .create_async()
        .await;

    let client = client(&server).await;
    let created = client.tuning_jobs().create(&supervised_job()).await.unwrap();
    assert_eq!(created.state, JobState::Pending);

    let done = client.tuning_jobs().get(created.name.as_deref().unwrap()).await.unwrap();
    let parameters = done.supervised_tuning_spec.unwrap().hyper_parameters.unwrap();
    assert_eq!(parameters.epoch_count, Some(4));
    assert_eq!(parameters.adapter_size, Some(AdapterSize::Other("ADAPTER_SIZE_SIXTY_FOUR".into())));
    let tuned = done.tuned_model.unwrap();
    assert_eq!((tuned.checkpoints[0].epoch, tuned.checkpoints[0].step), (Some(1), Some(10)));

    let answer = client
        .generate_content(&tuned.endpoint.unwrap(), &GenerateContentRequest::new("I love it"))
        .await
        .unwrap();
    assert_eq!(answer.text().as_deref(), Some("Positive"));
    for mock in [create, read, generate] {
        mock.assert_async().await;
    }
}

#[test]
fn a_job_tells_what_is_in_its_training_data() {
    let job: TuningJob = serde_json::from_value(json!({
        "tuningDataStats": {"supervisedTuningDataStats": {
            "tuningDatasetExampleCount": "500", "totalBillableTokenCount": "116834", "tuningStepCount": "20",
            "totalTruncatedExampleCount": "1", "truncatedExampleIndices": ["12"],
            "droppedExampleReasons": ["Too many tokens"],
            "userInputTokenDistribution": {
                "sum": "2500", "billableSum": "2500", "min": 3, "max": 9.5, "mean": 5, "median": "NaN", "p5": 3, "p95": 9,
                "buckets": [{"count": 500, "left": 3, "right": 9.5}]
            }
        }}
    }))
    .unwrap();
    let stats = job.tuning_data_stats.unwrap().supervised_tuning_data_stats.unwrap();
    assert_eq!(stats.total_billable_token_count, 116_834);
    assert_eq!(stats.truncated_example_indices, [12]);
    assert_eq!(stats.dropped_example_reasons, ["Too many tokens"]);
    let tokens = stats.user_input_token_distribution.unwrap();
    assert!((tokens.sum - 2500.0).abs() < f64::EPSILON);
    assert!((tokens.buckets[0].count - 500.0).abs() < f64::EPSILON);
    assert!(tokens.median.is_nan());
}

#[tokio::test]
async fn a_tuned_model_is_tuned_further_where_it_is() {
    let mut server = Server::new_async().await;
    let model = "projects/987654/locations/europe-west4/models/77@1";
    let create = post(
        &mut server,
        "/v1/projects/test-project/locations/europe-west4/tuningJobs",
        json!({
            "preTunedModel": {"tunedModelName": model, "checkpointId": "2"},
            "preferenceOptimizationSpec": {
                "trainingDatasetUri": "gs://bucket/pairs.jsonl",
                "validationDatasetUri": "gs://bucket/more.jsonl",
                "hyperParameters": {"epochCount": 2, "beta": 0.1},
                "exportLastCheckpointOnly": true
            }
        }),
        &json!({
            "name": "projects/987654/locations/europe-west4/tuningJobs/9",
            "preTunedModel": {"tunedModelName": model, "checkpointId": "2", "baseModel": "gemini-3.8-flash"},
            "state": "JOB_STATE_FAILED",
            "error": {"code": 3, "message": "Bad dataset"},
            "tuningDataStats": {"preferenceOptimizationDataStats": {
                "tuningDatasetExampleCount": "5", "droppedExampleIndices": ["2"],
                "scoresDistribution": {"sum": 2.5, "buckets": [{"count": "5", "left": 0, "right": 1}]}
            }}
        }),
    )
    .await;
    let client = client(&server).await;
    let spec = preference_spec();
    let job = TuningJob::from_tuned_model(PreTunedModel::new(model).with_checkpoint("2"))
        .with_preference_tuning(spec.clone());
    let failed = client.tuning_jobs().create(&job).await.unwrap();
    assert_eq!(failed.error.unwrap().message, "Bad dataset");
    assert_eq!(failed.pre_tuned_model.unwrap().base_model.as_deref(), Some("gemini-3.8-flash"));
    let stats = failed.tuning_data_stats.unwrap().preference_optimization_data_stats.unwrap();
    assert_eq!((stats.tuning_dataset_example_count, stats.tuning_step_count), (5, 0));
    let scores = stats.scores_distribution.unwrap();
    assert!((scores.sum - 2.5).abs() < f64::EPSILON);
    assert!((scores.buckets[0].count - 5.0).abs() < f64::EPSILON);

    // Only the registry name says which model to go on from.
    let endpoint = PreTunedModel::new("projects/987654/locations/europe-west4/endpoints/42");
    let job = TuningJob::from_tuned_model(endpoint).with_preference_tuning(spec);
    assert!(client.tuning_jobs().create(&job).await.is_err());
    create.assert_async().await;
}

#[tokio::test]
async fn a_tuned_model_of_another_project_is_refused() {
    let mut server = Server::new_async().await;
    let create = server.mock("POST", Matcher::Any).expect(0).create_async().await;
    let client = client(&server).await;
    let model = "projects/other-project/locations/europe-west4/models/77";
    let job = TuningJob::from_tuned_model(PreTunedModel::new(model));
    let jobs = client.tuning_jobs();
    for result in [jobs.create(&job).await, jobs.create_in("europe-west4", &job).await] {
        let error = result.unwrap_err();
        assert!(error.to_string().contains("names other-project"), "{error}");
    }
    create.assert_async().await;
}

#[tokio::test]
async fn jobs_are_listed_and_cancelled() {
    let mut server = Server::new_async().await;
    let list = server
        .mock("GET", format!("/v1/{PARENT}/tuningJobs").as_str())
        .match_query(Matcher::Exact("pageSize=2&pageToken=n%26x".into()))
        .with_body(
            json!({"tuningJobs": [{"name": "1"}, {"name": "2", "state": "JOB_STATE_CANCELLING"}]})
                .to_string(),
        )
        .create_async()
        .await;
    let empty =
        get(&mut server, "/v1/projects/test-project/locations/europe-west4/tuningJobs", &json!({}))
            .await;
    let cancel =
        post(&mut server, &format!("/v1/{PARENT}/tuningJobs/9:cancel"), json!({}), &json!({}))
            .await;
    let client = client(&server).await;
    let jobs = client.tuning_jobs();
    let request = ListJobsRequest::new().with_page_size(2).with_page_token("n&x");
    let page = jobs.list(&request).await.unwrap();
    assert_eq!(page.tuning_jobs[0].state, JobState::Unspecified);
    assert_eq!(page.tuning_jobs[1].state, JobState::Cancelling);
    let page = jobs.list_in("europe-west4", &ListJobsRequest::new()).await.unwrap();
    assert!(page.tuning_jobs.is_empty());
    jobs.cancel("9").await.unwrap();
    assert!(jobs.get("projects/p/locations/l/batchPredictionJobs/9").await.is_err());
    for mock in [list, empty, cancel] {
        mock.assert_async().await;
    }
}

#[tokio::test]
async fn a_failed_create_is_not_repeated() {
    let mut server = Server::new_async().await;
    let create = server
        .mock("POST", format!("/v1/{PARENT}/tuningJobs").as_str())
        .with_status(503)
        .with_body("Try later")
        .expect(1)
        .create_async()
        .await;
    let config = Config {
        project_id: "test-project".into(),
        base_url_override: Some(server.url()),
        max_retries: 3,
        ..Config::default()
    };
    let client =
        VertexClient::with_config_and_auth_provider(config, Box::new(TestAuth)).await.unwrap();
    let job = TuningJob::new("gemini-3.8-flash")
        .with_supervised_tuning(SupervisedTuningSpec::new("gs://bucket/train.jsonl"));
    let error = client.tuning_jobs().create(&job).await.unwrap_err();
    assert!(error.to_string().contains("Try later"), "{error}");
    create.assert_async().await;
}

#[tokio::test]
async fn a_full_base_model_name_decides_where_the_job_runs() {
    let mut server = Server::new_async().await;
    let model = "projects/test-project/locations/europe-west4/publishers/google/models/gemini-9";
    let create = server
        .mock("POST", "/v1/projects/test-project/locations/europe-west4/tuningJobs")
        .match_body(Matcher::Json(json!({"baseModel": model})))
        .with_body("{}")
        .expect(4)
        .create_async()
        .await;
    let elsewhere = server
        .mock("POST", format!("/v1/{PARENT}/tuningJobs").as_str())
        .expect(0)
        .create_async()
        .await;
    let client = client(&server).await;
    let jobs = client.tuning_jobs();
    for name in [model.to_string(), format!(" {model}\n")] {
        let job = TuningJob::new(&name);
        jobs.create(&job).await.unwrap();
        jobs.create_in("europe-west4", &job).await.unwrap();
        let error = jobs.create_in("us-central1", &job).await.unwrap_err();
        assert!(error.to_string().contains("europe-west4"), "{error}");
        let other = TuningJob::new(name.replace("test-project", "other"));
        for result in [jobs.create(&other).await, jobs.create_in("us-central1", &other).await] {
            let error = result.unwrap_err();
            assert!(error.to_string().contains("names other"), "{error}");
        }
    }
    let mut both = TuningJob::new(model);
    both.pre_tuned_model = Some(PreTunedModel::new(format!("{PARENT}/models/77")));
    for result in [jobs.create(&both).await, jobs.create_in("us-central1", &both).await] {
        let error = result.unwrap_err();
        assert!(matches!(error, VertexError::Configuration { .. }), "{error}");
        assert!(error.to_string().contains("not both"), "{error}");
    }
    create.assert_async().await;
    elsewhere.assert_async().await;
}

#[tokio::test]
async fn a_configured_publisher_location_decides_where_a_job_runs() {
    let mut server = Server::new_async().await;
    let create = server
        .mock("POST", "/v1/projects/test-project/locations/europe-west4/tuningJobs")
        .with_body("{}")
        .create_async()
        .await;
    let config = Config {
        project_id: "test-project".into(),
        base_url_override: Some(server.url()),
        publisher_locations: [("google".to_string(), "europe-west4".to_string())].into(),
        ..Config::default()
    };
    let client =
        VertexClient::with_config_and_auth_provider(config, Box::new(TestAuth)).await.unwrap();
    client.tuning_jobs().create(&TuningJob::new("gemini-3.8-flash")).await.unwrap();
    create.assert_async().await;
}
