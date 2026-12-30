//! Batch prediction jobs: many requests to one model, answered within hours
//! instead of seconds.
//!
//! A job reads its requests from Cloud Storage or `BigQuery` and writes its
//! answers there. In a Cloud Storage file, each line holds one request. For
//! Gemini that is `{"request": ...}` around a serialized
//! [`GenerateContentRequest`](crate::GenerateContentRequest).
//!
//! ```rust,no_run
//! use threatflux_vertex_rust_sdk::{
//!     BatchInputConfig, BatchOutputConfig, BatchPredictionJob, VertexClient,
//! };
//!
//! # async fn example(client: VertexClient) -> threatflux_vertex_rust_sdk::Result<()> {
//! let job = client
//!     .batch_jobs()
//!     .create(&BatchPredictionJob::new(
//!         "nightly-summaries",
//!         "gemini-3.8-flash",
//!         BatchInputConfig::gcs(["gs://my-bucket/requests.jsonl"]),
//!         BatchOutputConfig::gcs("gs://my-bucket/answers"),
//!     ))
//!     .await?;
//! let job = client.batch_jobs().get(job.name.as_deref().unwrap_or_default()).await?;
//! if job.state.is_finished() {
//!     println!("{:?}", job.output_info);
//! }
//! # Ok(())
//! # }
//! ```

use crate::cache::{decode, EncryptionSpec};
use crate::client::{ResourceName, VertexClient};
use crate::error::{Result, VertexError};
use crate::jobs::{JobError, JobState, Jobs, ListJobsRequest};
use crate::model_descriptor::ModelDescriptor;
use crate::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

/// A batch prediction job
///
/// [`Self::new`] sets what the service needs to create one. The service fills
/// in the fields from `name` on, and ignores them in a new job.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BatchPredictionJob {
    /// Name to show for the job
    pub display_name: String,
    /// Model that answers the requests
    ///
    /// A new job takes a short ID, a publisher model path, or a tuned model as
    /// `projects/{project}/locations/{location}/models/{model}`.
    pub model: String,
    /// Where the requests are
    pub input_config: BatchInputConfig,
    /// Where the answers go
    pub output_config: BatchOutputConfig,
    /// Parameters for models that take them apart from the requests
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_parameters: Option<Value>,
    /// Labels to organize jobs and their costs
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub labels: HashMap<String, String>,
    /// Service account that the job runs as
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_account: Option<String>,
    /// Customer-managed encryption key for the job
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encryption_spec: Option<EncryptionSpec>,
    /// Resource name, which the other calls of [`BatchJobsApi`] take
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Version of the model that answers the requests
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_version_id: Option<String>,
    /// State of the job
    #[serde(skip_serializing_if = "JobState::is_unspecified")]
    pub state: JobState,
    /// Why the job failed or was cancelled
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JobError>,
    /// Problems with a part of the job, such as a file that cannot be read.
    /// Holds up to 20 entries.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub partial_failures: Vec<JobError>,
    /// Where the job put its answers
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_info: Option<BatchOutputInfo>,
    /// How many requests succeeded and failed
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_stats: Option<BatchCompletionStats>,
    /// Time when the job was created
    #[serde(skip_serializing_if = "Option::is_none")]
    pub create_time: Option<Timestamp>,
    /// Time when the job first ran
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_time: Option<Timestamp>,
    /// Time when the job ended
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_time: Option<Timestamp>,
    /// Time when the job last changed
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_time: Option<Timestamp>,
}

impl BatchPredictionJob {
    /// Describe a new job
    #[must_use]
    pub fn new<N: Into<String>, M: Into<String>>(
        display_name: N,
        model: M,
        input_config: BatchInputConfig,
        output_config: BatchOutputConfig,
    ) -> Self {
        Self {
            display_name: display_name.into(),
            model: model.into(),
            input_config,
            output_config,
            ..Self::default()
        }
    }

    /// Add a label
    #[must_use]
    pub fn with_label<K: Into<String>, V: Into<String>>(mut self, key: K, value: V) -> Self {
        self.labels.insert(key.into(), value.into());
        self
    }

    /// Run the job as a service account
    #[must_use]
    pub fn with_service_account<S: Into<String>>(mut self, service_account: S) -> Self {
        self.service_account = Some(service_account.into());
        self
    }

    /// Encrypt the job with a Cloud KMS key in the same region
    #[must_use]
    pub fn with_kms_key<S: Into<String>>(mut self, kms_key_name: S) -> Self {
        self.encryption_spec = Some(EncryptionSpec::new(kms_key_name));
        self
    }
}

/// Where a batch job reads its requests. Holds one source.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BatchInputConfig {
    /// Format of the requests: `jsonl`, `bigquery`, or `vertex-dataset`
    pub instances_format: String,
    /// Files in Cloud Storage
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gcs_source: Option<GcsSource>,
    /// Table in `BigQuery`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bigquery_source: Option<BigQuerySource>,
    /// Multimodal dataset on Vertex AI
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertex_multimodal_dataset_source: Option<MultimodalDatasetSource>,
}

impl BatchInputConfig {
    /// Read JSON Lines files, named as `gs://` URIs that may hold wildcards
    #[must_use]
    pub fn gcs<I: IntoIterator<Item = S>, S: Into<String>>(uris: I) -> Self {
        let uris = uris.into_iter().map(Into::into).collect();
        Self {
            instances_format: "jsonl".to_string(),
            gcs_source: Some(GcsSource { uris }),
            ..Self::default()
        }
    }

    /// Read a table, named as `bq://project.dataset.table`
    #[must_use]
    pub fn bigquery<S: Into<String>>(input_uri: S) -> Self {
        Self {
            instances_format: "bigquery".to_string(),
            bigquery_source: Some(BigQuerySource { input_uri: input_uri.into() }),
            ..Self::default()
        }
    }

    /// Read a dataset, named as
    /// `projects/{project}/locations/{location}/datasets/{dataset}`
    #[must_use]
    pub fn multimodal_dataset<S: Into<String>>(dataset_name: S) -> Self {
        Self {
            instances_format: "vertex-dataset".to_string(),
            vertex_multimodal_dataset_source: Some(MultimodalDatasetSource {
                dataset_name: dataset_name.into(),
            }),
            ..Self::default()
        }
    }
}

/// Files in Cloud Storage
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GcsSource {
    /// `gs://` URIs, which may hold wildcards
    pub uris: Vec<String>,
}

/// Table in `BigQuery`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BigQuerySource {
    /// `bq://project.dataset.table`
    pub input_uri: String,
}

/// Multimodal dataset on Vertex AI
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MultimodalDatasetSource {
    /// `projects/{project}/locations/{location}/datasets/{dataset}`
    pub dataset_name: String,
}

/// Where a batch job writes its answers. Holds one destination.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BatchOutputConfig {
    /// Format of the answers: `jsonl`, `bigquery`, or `vertex-dataset`
    pub predictions_format: String,
    /// Directory in Cloud Storage
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gcs_destination: Option<GcsDestination>,
    /// Place in `BigQuery`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bigquery_destination: Option<BigQueryDestination>,
    /// New multimodal dataset on Vertex AI
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertex_multimodal_dataset_destination: Option<MultimodalDatasetDestination>,
}

impl BatchOutputConfig {
    /// Write JSON Lines files to a new directory under a `gs://` URI
    #[must_use]
    pub fn gcs<S: Into<String>>(output_uri_prefix: S) -> Self {
        Self {
            predictions_format: "jsonl".to_string(),
            gcs_destination: Some(GcsDestination { output_uri_prefix: output_uri_prefix.into() }),
            ..Self::default()
        }
    }

    /// Write to a new table under `bq://project`, `bq://project.dataset`, or
    /// `bq://project.dataset.table`
    #[must_use]
    pub fn bigquery<S: Into<String>>(output_uri: S) -> Self {
        Self {
            predictions_format: "bigquery".to_string(),
            bigquery_destination: Some(BigQueryDestination { output_uri: output_uri.into() }),
            ..Self::default()
        }
    }

    /// Write to a new multimodal dataset
    #[must_use]
    pub fn multimodal_dataset(destination: MultimodalDatasetDestination) -> Self {
        Self {
            predictions_format: "vertex-dataset".to_string(),
            vertex_multimodal_dataset_destination: Some(destination),
            ..Self::default()
        }
    }
}

/// Directory in Cloud Storage
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcsDestination {
    /// `gs://` URI of the directory
    pub output_uri_prefix: String,
}

/// Place in `BigQuery`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BigQueryDestination {
    /// `bq://project`, `bq://project.dataset`, or `bq://project.dataset.table`
    ///
    /// Vertex creates what the URI leaves out. A table that it names must not
    /// exist yet, and its dataset must.
    pub output_uri: String,
}

/// New multimodal dataset on Vertex AI
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MultimodalDatasetDestination {
    /// Name to show for the dataset
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Table that holds the dataset. The service picks one when this is unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bigquery_destination: Option<BigQueryDestination>,
}

/// Where a batch job put its answers
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BatchOutputInfo {
    /// Directory that the job created in Cloud Storage
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gcs_output_directory: Option<String>,
    /// `BigQuery` dataset that the job wrote to
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bigquery_output_dataset: Option<String>,
    /// `BigQuery` table that the job created
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bigquery_output_table: Option<String>,
    /// Multimodal dataset that the job created
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertex_multimodal_dataset_name: Option<String>,
}

/// How many requests of a batch job succeeded and failed
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BatchCompletionStats {
    /// Requests that were answered
    #[serde(deserialize_with = "crate::int64::number")]
    pub successful_count: i64,
    /// Requests that met an error
    #[serde(deserialize_with = "crate::int64::number")]
    pub failed_count: i64,
    /// Requests that the job did not finish, or -1 when that is unknown
    #[serde(deserialize_with = "crate::int64::number")]
    pub incomplete_count: i64,
}

/// One page of batch prediction jobs
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ListBatchPredictionJobsResponse {
    /// Jobs on this page
    pub batch_prediction_jobs: Vec<BatchPredictionJob>,
    /// Token for the next page, when there is one
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_page_token: Option<String>,
}

/// Batch prediction jobs API
///
/// Methods that take a job accept its full resource name, which
/// [`BatchPredictionJob::name`] holds after a create, or its bare ID. A bare ID
/// is looked up in the client's location. Prefer the full name, because
/// [`Self::create`] puts the job where the model is served, and that can differ
/// from the client's location.
pub struct BatchJobsApi<'a> {
    client: &'a VertexClient,
}

impl<'a> BatchJobsApi<'a> {
    /// Create a new batch prediction jobs API instance
    #[must_use]
    pub const fn new(client: &'a VertexClient) -> Self {
        Self { client }
    }

    /// Start a job in the location that the client uses for its model
    ///
    /// A tuned model runs in its own location. Claude batches need a single
    /// region. Without a location for Claude in the configuration or in the model
    /// name, the job starts in the client's location. Use [`Self::create_in`] to
    /// pick another one.
    ///
    /// The job is billable. The request is sent once, without retries. After a
    /// failure that leaves the outcome open, such as a timeout, look for the job
    /// with [`Self::list_in`] in the location where it was to start before you
    /// try again. [`Self::list`] sees only the client's own location. To know the
    /// location for certain, name it with [`Self::create_in`].
    ///
    /// # Errors
    ///
    /// Returns an error when the model name is invalid or gives another project, a
    /// Claude job has no single region to run in, or the API returns an
    /// unsuccessful response.
    pub async fn create(&self, job: &BatchPredictionJob) -> Result<BatchPredictionJob> {
        let Place { mut location, model, is_named } = self.place(&job.model)?;
        if model.starts_with("publishers/anthropic/") && !is_single_region(&location) {
            // Only the SDK's own default gives way. A location that somebody
            // chose may be there to keep the data in place.
            if !is_named && self.client.publisher_location("anthropic").is_none() {
                location = self.client.location().to_string();
            }
        }
        self.send(&location, model, job).await
    }

    /// Start a job in a given location
    ///
    /// The request is sent once, as [`Self::create`] explains. After a timeout,
    /// look for the job with [`Self::list_in`] and the same location.
    ///
    /// # Errors
    ///
    /// Returns an error when the model name or location is invalid, when a full
    /// model name gives another project or location, when a Claude job is for `global` or a
    /// multi-region, or when the API returns an unsuccessful response.
    pub async fn create_in(
        &self,
        location: &str,
        job: &BatchPredictionJob,
    ) -> Result<BatchPredictionJob> {
        let place = self.place(&job.model)?;
        if place.is_named && !place.location.eq_ignore_ascii_case(location) {
            return Err(VertexError::configuration(format!(
                "The job is for {location}, but the model is in {}",
                place.location
            )));
        }
        self.send(location, place.model, job).await
    }

    /// Get a job by resource name or ID
    ///
    /// # Errors
    ///
    /// Returns an error when the job cannot be fetched or parsed.
    pub async fn get(&self, job: &str) -> Result<BatchPredictionJob> {
        self.jobs().get(job).await
    }

    /// List the jobs in the client's location
    ///
    /// # Errors
    ///
    /// Returns an error when the jobs cannot be fetched or parsed.
    pub async fn list(&self, request: &ListJobsRequest) -> Result<ListBatchPredictionJobsResponse> {
        self.list_in(self.client.location(), request).await
    }

    /// List the jobs in another location, such as `global`
    ///
    /// # Errors
    ///
    /// Returns an error when the location is invalid, or the jobs cannot be
    /// fetched or parsed.
    pub async fn list_in(
        &self,
        location: &str,
        request: &ListJobsRequest,
    ) -> Result<ListBatchPredictionJobsResponse> {
        self.jobs().list(location, request).await
    }

    /// Ask the service to cancel a job, by resource name or ID
    ///
    /// The job may still complete or fail. Its state tells.
    ///
    /// # Errors
    ///
    /// Returns an error when the service refuses the request.
    pub async fn cancel(&self, job: &str) -> Result<()> {
        self.jobs().cancel(job).await
    }

    /// Delete a job that has ended, by resource name or ID
    ///
    /// The service may finish the deletion after this returns. It keeps the
    /// answers that the job wrote.
    ///
    /// # Errors
    ///
    /// Returns an error when the service refuses the request or reports that
    /// the deletion failed.
    pub async fn delete(&self, job: &str) -> Result<()> {
        let request = self.client.http_client().delete(self.jobs().url(job)?);
        let response = self.client.authorize(request).await?.send().await?;
        let action = format!("delete job {job}");
        let operation: DeleteOperation = decode(response, &action).await?;
        operation.error.map_or(Ok(()), |error| {
            Err(VertexError::Api {
                code: error.code.to_string(),
                message: format!("Failed to {action}: {}", error.message),
            })
        })
    }

    const fn jobs(&self) -> Jobs<'a> {
        Jobs { client: self.client, collection: "batchPredictionJobs" }
    }

    /// Where to run a job for this model, and what the API calls the model.
    fn place(&self, model: &str) -> Result<Place> {
        let model = model.trim();
        if model.starts_with("projects/") && !model.contains("/publishers/") {
            let tuned = ResourceName::parse(model, "models")?;
            self.client.check_registry_project(tuned.project)?;
            let location = tuned.location.to_string();
            return Ok(Place { location, model: model.to_string(), is_named: true });
        }
        let descriptor = ModelDescriptor::parse(model)?;
        let context = self.client.model_request_context(&descriptor);
        let is_named = self.client.location_in_project(&descriptor)?.is_some();
        let location = context.location().to_string();
        Ok(Place { location, model: context.relative_path, is_named })
    }

    async fn send(
        &self,
        location: &str,
        model: String,
        job: &BatchPredictionJob,
    ) -> Result<BatchPredictionJob> {
        if model.starts_with("publishers/anthropic/") && !is_single_region(location) {
            return Err(VertexError::configuration(format!(
                "Claude batch jobs need a single region, not {location}. \
                 Set one with BatchJobsApi::create_in and the short model ID."
            )));
        }
        self.jobs().create(location, &BatchPredictionJob { model, ..job.clone() }).await
    }
}

/// Where a job runs, and what the API calls its model.
struct Place {
    location: String,
    model: String,
    /// Whether the location comes from the model's full name.
    is_named: bool,
}

/// The part of a deletion's `google.longrunning.Operation` that matters here.
#[derive(Deserialize)]
struct DeleteOperation {
    #[serde(default)]
    error: Option<JobError>,
}

fn is_single_region(location: &str) -> bool {
    // Regions look like `us-east5`. The others are `global`, `us`, and `eu`.
    location.contains('-')
}
