//! Tuning jobs: fitting a model to your own examples.
//!
//! A finished job names the endpoint that serves its model. Pass that name to
//! [`VertexClient::generate_content`] and the other generation calls in place
//! of a model ID.
//!
//! ```rust,no_run
//! use threatflux_vertex_rust_sdk::{
//!     GenerateContentRequest, SupervisedTuningSpec, TuningJob, VertexClient,
//! };
//!
//! # async fn example(client: VertexClient) -> threatflux_vertex_rust_sdk::Result<()> {
//! let spec = SupervisedTuningSpec::new("gs://my-bucket/examples.jsonl");
//! let job = client
//!     .tuning_jobs()
//!     .create(&TuningJob::new("gemini-3.8-flash").with_supervised_tuning(spec))
//!     .await?;
//! let job = client.tuning_jobs().get(job.name.as_deref().unwrap_or_default()).await?;
//! if let Some(endpoint) = job.tuned_model.and_then(|model| model.endpoint) {
//!     let request = GenerateContentRequest::new("Is this review positive?");
//!     client.generate_content(&endpoint, &request).await?;
//! }
//! # Ok(())
//! # }
//! ```

use crate::cache::EncryptionSpec;
use crate::client::{ResourceName, VertexClient};
use crate::error::{Result, VertexError};
use crate::jobs::{JobError, JobState, Jobs, ListJobsRequest};
use crate::model_descriptor::ModelDescriptor;
use crate::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A tuning job
///
/// A new job needs one model to start from, by [`Self::new`] or
/// [`Self::from_tuned_model`], and one tuning spec. The service fills in the
/// fields from `name` on, and ignores them in a new job.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TuningJob {
    /// Base model to tune. Not every model can be tuned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_model: Option<String>,
    /// Tuned model to tune further
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pre_tuned_model: Option<PreTunedModel>,
    /// Settings for supervised tuning
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supervised_tuning_spec: Option<SupervisedTuningSpec>,
    /// Settings for preference tuning
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preference_optimization_spec: Option<PreferenceOptimizationSpec>,
    /// Name to show for the tuned model
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tuned_model_display_name: Option<String>,
    /// Description of the job
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Labels for the job, its model, and its endpoint
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub labels: HashMap<String, String>,
    /// Service account that the job runs as
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_account: Option<String>,
    /// Customer-managed encryption key for all that the job creates
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encryption_spec: Option<EncryptionSpec>,
    /// Resource name, which the other calls of [`TuningJobsApi`] take
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// State of the job
    #[serde(skip_serializing_if = "JobState::is_unspecified")]
    pub state: JobState,
    /// Why the job failed or was cancelled
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JobError>,
    /// The model that came out of the job
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tuned_model: Option<TunedModel>,
    /// What the service found in the training data
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tuning_data_stats: Option<TuningDataStats>,
    /// Experiment that holds the metrics of the job
    #[serde(skip_serializing_if = "Option::is_none")]
    pub experiment: Option<String>,
    /// Metrics of the job in Cloud Storage
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gcs_metrics_uri: Option<String>,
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

impl TuningJob {
    /// Tune a base model
    #[must_use]
    pub fn new<S: Into<String>>(base_model: S) -> Self {
        Self { base_model: Some(base_model.into()), ..Self::default() }
    }

    /// Tune a tuned model further, also known as continuous tuning
    #[must_use]
    pub fn from_tuned_model(model: PreTunedModel) -> Self {
        Self { pre_tuned_model: Some(model), ..Self::default() }
    }

    /// Learn from examples of good answers
    #[must_use]
    pub fn with_supervised_tuning(mut self, spec: SupervisedTuningSpec) -> Self {
        self.supervised_tuning_spec = Some(spec);
        self
    }

    /// Learn from pairs of preferred and dispreferred answers
    #[must_use]
    pub fn with_preference_tuning(mut self, spec: PreferenceOptimizationSpec) -> Self {
        self.preference_optimization_spec = Some(spec);
        self
    }

    /// Set the name to show for the tuned model
    #[must_use]
    pub fn with_tuned_model_display_name<S: Into<String>>(mut self, display_name: S) -> Self {
        self.tuned_model_display_name = Some(display_name.into());
        self
    }

    /// Describe the job
    #[must_use]
    pub fn with_description<S: Into<String>>(mut self, description: S) -> Self {
        self.description = Some(description.into());
        self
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

    /// Encrypt what the job creates with a Cloud KMS key in the same region
    #[must_use]
    pub fn with_kms_key<S: Into<String>>(mut self, kms_key_name: S) -> Self {
        self.encryption_spec = Some(EncryptionSpec::new(kms_key_name));
        self
    }
}

/// A tuned model to tune further
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PreTunedModel {
    /// `projects/{project}/locations/{location}/models/{model}`, with an
    /// optional `@{version}`
    ///
    /// The model must be in the client's project. The SDK refuses another project
    /// ID, and leaves it to the service to check a project number.
    pub tuned_model_name: String,
    /// Checkpoint to start from instead of the default one
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint_id: Option<String>,
    /// Base model that it was tuned from. Filled in by the service.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_model: Option<String>,
}

impl PreTunedModel {
    /// Start from a tuned model, named as in [`TunedModel::model`]
    #[must_use]
    pub fn new<S: Into<String>>(tuned_model_name: S) -> Self {
        Self { tuned_model_name: tuned_model_name.into(), ..Self::default() }
    }

    /// Start from one of the model's checkpoints
    #[must_use]
    pub fn with_checkpoint<S: Into<String>>(mut self, checkpoint_id: S) -> Self {
        self.checkpoint_id = Some(checkpoint_id.into());
        self
    }
}

/// Settings for supervised tuning
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SupervisedTuningSpec {
    /// Training examples: a JSON Lines file as a `gs://` URI, or the resource
    /// name of a multimodal dataset
    pub training_dataset_uri: String,
    /// Validation examples, in the same form
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validation_dataset_uri: Option<String>,
    /// Tuning parameters that replace the service's defaults
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hyper_parameters: Option<SupervisedHyperParameters>,
    /// Whether to keep only the last checkpoint
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_last_checkpoint_only: Option<bool>,
}

impl SupervisedTuningSpec {
    /// Train on a dataset
    #[must_use]
    pub fn new<S: Into<String>>(training_dataset_uri: S) -> Self {
        Self { training_dataset_uri: training_dataset_uri.into(), ..Self::default() }
    }

    /// Validate on a second dataset
    #[must_use]
    pub fn with_validation_dataset<S: Into<String>>(mut self, uri: S) -> Self {
        self.validation_dataset_uri = Some(uri.into());
        self
    }

    /// Replace the service's tuning parameters
    #[must_use]
    pub fn with_hyper_parameters(mut self, parameters: SupervisedHyperParameters) -> Self {
        self.hyper_parameters = Some(parameters);
        self
    }

    /// Choose whether to keep only the last checkpoint
    #[must_use]
    pub const fn with_last_checkpoint_only(mut self, last_only: bool) -> Self {
        self.export_last_checkpoint_only = Some(last_only);
        self
    }
}

/// Parameters for supervised tuning
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SupervisedHyperParameters {
    /// Passes over the training examples
    #[serde(deserialize_with = "crate::int64::option", skip_serializing_if = "Option::is_none")]
    pub epoch_count: Option<i64>,
    /// Factor on the recommended learning rate
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learning_rate_multiplier: Option<f64>,
    /// Size of the adapter that holds what the model learns
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adapter_size: Option<AdapterSize>,
}

/// Settings for preference tuning
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PreferenceOptimizationSpec {
    /// Training examples in a JSON Lines file, as a `gs://` URI
    pub training_dataset_uri: String,
    /// Validation examples, in the same form
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validation_dataset_uri: Option<String>,
    /// Tuning parameters that replace the service's defaults
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hyper_parameters: Option<PreferenceOptimizationHyperParameters>,
    /// Whether to keep only the last checkpoint
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_last_checkpoint_only: Option<bool>,
}

impl PreferenceOptimizationSpec {
    /// Train on a dataset
    #[must_use]
    pub fn new<S: Into<String>>(training_dataset_uri: S) -> Self {
        Self { training_dataset_uri: training_dataset_uri.into(), ..Self::default() }
    }

    /// Validate on a second dataset
    #[must_use]
    pub fn with_validation_dataset<S: Into<String>>(mut self, uri: S) -> Self {
        self.validation_dataset_uri = Some(uri.into());
        self
    }

    /// Replace the service's tuning parameters
    #[must_use]
    pub fn with_hyper_parameters(
        mut self,
        parameters: PreferenceOptimizationHyperParameters,
    ) -> Self {
        self.hyper_parameters = Some(parameters);
        self
    }

    /// Choose whether to keep only the last checkpoint
    #[must_use]
    pub const fn with_last_checkpoint_only(mut self, last_only: bool) -> Self {
        self.export_last_checkpoint_only = Some(last_only);
        self
    }
}

/// Parameters for preference tuning
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PreferenceOptimizationHyperParameters {
    /// Passes over the training examples
    #[serde(deserialize_with = "crate::int64::option", skip_serializing_if = "Option::is_none")]
    pub epoch_count: Option<i64>,
    /// Factor on the recommended learning rate
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learning_rate_multiplier: Option<f64>,
    /// Size of the adapter that holds what the model learns
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adapter_size: Option<AdapterSize>,
    /// How strongly to keep the model near where it started
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beta: Option<f64>,
}

/// Size of a tuning adapter. Which sizes work depends on the model.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum AdapterSize {
    /// Let the service choose
    #[default]
    #[serde(rename = "ADAPTER_SIZE_UNSPECIFIED")]
    Unspecified,
    /// Size 1
    #[serde(rename = "ADAPTER_SIZE_ONE")]
    One,
    /// Size 2
    #[serde(rename = "ADAPTER_SIZE_TWO")]
    Two,
    /// Size 4
    #[serde(rename = "ADAPTER_SIZE_FOUR")]
    Four,
    /// Size 8
    #[serde(rename = "ADAPTER_SIZE_EIGHT")]
    Eight,
    /// Size 16
    #[serde(rename = "ADAPTER_SIZE_SIXTEEN")]
    Sixteen,
    /// Size 32
    #[serde(rename = "ADAPTER_SIZE_THIRTY_TWO")]
    ThirtyTwo,
    /// A size that this version does not know
    #[serde(untagged)]
    Other(String),
}

/// The model that came out of a tuning job
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TunedModel {
    /// Name in the model registry, for batch jobs and for tuning it further
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Endpoint that serves the default checkpoint, for generation calls
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    /// Checkpoints of the model, when the job kept them
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checkpoints: Vec<TunedModelCheckpoint>,
}

/// State of a tuned model partway through its tuning
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TunedModelCheckpoint {
    /// ID of the checkpoint
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint_id: Option<String>,
    /// Passes over the training examples so far
    #[serde(deserialize_with = "crate::int64::option", skip_serializing_if = "Option::is_none")]
    pub epoch: Option<i64>,
    /// Tuning steps so far
    #[serde(deserialize_with = "crate::int64::option", skip_serializing_if = "Option::is_none")]
    pub step: Option<i64>,
    /// Endpoint that serves the checkpoint, for generation calls
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
}

/// What the service found in the training data. Holds the stats that match the
/// kind of tuning.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TuningDataStats {
    /// Stats for supervised tuning
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supervised_tuning_data_stats: Option<SupervisedTuningDataStats>,
    /// Stats for preference tuning
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preference_optimization_data_stats: Option<PreferenceOptimizationDataStats>,
}

/// Training data stats for supervised tuning
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SupervisedTuningDataStats {
    /// Examples in the dataset
    #[serde(deserialize_with = "crate::int64::number")]
    pub tuning_dataset_example_count: i64,
    /// Tokens that the job bills
    #[serde(deserialize_with = "crate::int64::number")]
    pub total_billable_token_count: i64,
    /// Tuning steps in the job
    #[serde(deserialize_with = "crate::int64::number")]
    pub tuning_step_count: i64,
    /// Examples that were dropped, such as for having too many tokens
    #[serde(deserialize_with = "crate::int64::number")]
    pub total_truncated_example_count: i64,
    /// Positions of some of the dropped examples, counted from 1
    #[serde(deserialize_with = "crate::int64::list", skip_serializing_if = "Vec::is_empty")]
    pub truncated_example_indices: Vec<i64>,
    /// Why each example in `truncated_example_indices` was dropped
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dropped_example_reasons: Vec<String>,
    /// Input tokens per example
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_input_token_distribution: Option<DatasetDistribution>,
    /// Output tokens per example
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_output_token_distribution: Option<DatasetDistribution>,
    /// Messages per example
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_message_per_example_distribution: Option<DatasetDistribution>,
}

/// Training data stats for preference tuning
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PreferenceOptimizationDataStats {
    /// Examples in the dataset
    #[serde(deserialize_with = "crate::int64::number")]
    pub tuning_dataset_example_count: i64,
    /// Tokens that the job bills
    #[serde(deserialize_with = "crate::int64::number")]
    pub total_billable_token_count: i64,
    /// Tuning steps in the job
    #[serde(deserialize_with = "crate::int64::number")]
    pub tuning_step_count: i64,
    /// Positions of some of the dropped examples, counted from 1
    #[serde(deserialize_with = "crate::int64::list", skip_serializing_if = "Vec::is_empty")]
    pub dropped_example_indices: Vec<i64>,
    /// Why each example in `dropped_example_indices` was dropped
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dropped_example_reasons: Vec<String>,
    /// Input tokens per example
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_input_token_distribution: Option<DatasetDistribution>,
    /// Output tokens per example
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_output_token_distribution: Option<DatasetDistribution>,
    /// Scores of the answers
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scores_distribution: Option<DatasetDistribution>,
    /// How far the scores within one example differ
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score_variance_per_example_distribution: Option<DatasetDistribution>,
}

/// How a value is spread over the examples of a dataset
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DatasetDistribution {
    /// Sum of the values
    #[serde(deserialize_with = "crate::float::required")]
    pub sum: f64,
    /// Smallest value
    #[serde(deserialize_with = "crate::float::required")]
    pub min: f64,
    /// Largest value
    #[serde(deserialize_with = "crate::float::required")]
    pub max: f64,
    /// Mean of the values
    #[serde(deserialize_with = "crate::float::required")]
    pub mean: f64,
    /// Median of the values
    #[serde(deserialize_with = "crate::float::required")]
    pub median: f64,
    /// 5th percentile
    #[serde(deserialize_with = "crate::float::required")]
    pub p5: f64,
    /// 95th percentile
    #[serde(deserialize_with = "crate::float::required")]
    pub p95: f64,
    /// Bars of a histogram
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub buckets: Vec<DistributionBucket>,
}

/// One bar of a histogram
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DistributionBucket {
    /// Number of values in the bar
    #[serde(deserialize_with = "crate::float::required")]
    pub count: f64,
    /// Lower bound
    #[serde(deserialize_with = "crate::float::required")]
    pub left: f64,
    /// Upper bound
    #[serde(deserialize_with = "crate::float::required")]
    pub right: f64,
}

/// One page of tuning jobs
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ListTuningJobsResponse {
    /// Jobs on this page
    pub tuning_jobs: Vec<TuningJob>,
    /// Token for the next page, when there is one
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_page_token: Option<String>,
}

/// Tuning jobs API
///
/// Methods that take a job accept its full resource name, which
/// [`TuningJob::name`] holds after a create, or its bare ID. A bare ID is looked
/// up in the client's location.
pub struct TuningJobsApi<'a> {
    client: &'a VertexClient,
}

impl<'a> TuningJobsApi<'a> {
    /// Create a new tuning jobs API instance
    #[must_use]
    pub const fn new(client: &'a VertexClient) -> Self {
        Self { client }
    }

    /// Start a tuning job
    ///
    /// The job runs in the location that the full name of its base model or of
    /// the tuned model it starts from gives, otherwise in the one that
    /// `publisher_locations` sets for the base model's publisher, and otherwise in
    /// the client's location. The tuned model and its endpoint stay there.
    ///
    /// The job is billable. The request is sent once, without retries. After a
    /// failure that leaves the outcome open, such as a timeout, look for the job
    /// with [`Self::list_in`] in that location before you try again.
    /// [`Self::list`] sees only the client's own location.
    ///
    /// # Errors
    ///
    /// Returns an error when the job names both a base model and a tuned one, when
    /// the name of the model to start from is invalid or gives another project, or
    /// when the API returns an unsuccessful response.
    pub async fn create(&self, job: &TuningJob) -> Result<TuningJob> {
        let Source { base_model, publisher, location } = self.source(job)?;
        let location =
            location.or_else(|| publisher.and_then(|name| self.client.publisher_location(&name)));
        let location = location.as_deref().unwrap_or_else(|| self.client.location());
        self.jobs().create(location, &TuningJob { base_model, ..job.clone() }).await
    }

    /// Check the names of the models that the job starts from.
    fn source(&self, job: &TuningJob) -> Result<Source> {
        if job.base_model.is_some() && job.pre_tuned_model.is_some() {
            return Err(VertexError::configuration(
                "A tuning job starts from either base_model or pre_tuned_model, not both",
            ));
        }
        let mut source = Source::default();
        // The name that is checked here is also the one that is sent.
        if let Some(name) = job.base_model.as_deref().map(str::trim) {
            let model = ModelDescriptor::parse(name)?;
            source.location = self.client.location_in_project(&model)?.map(ToString::to_string);
            source.publisher = Some(model.publisher().to_string());
            source.base_model = Some(name.to_string());
        }
        if let Some(model) = &job.pre_tuned_model {
            let name = ResourceName::parse(&model.tuned_model_name, "models")?;
            self.client.check_registry_project(name.project)?;
            source.location = Some(name.location.to_string());
        }
        Ok(source)
    }

    /// Start a tuning job in a given location
    ///
    /// The request is sent once, as [`Self::create`] explains. After a timeout,
    /// look for the job with [`Self::list_in`] and the same location.
    ///
    /// # Errors
    ///
    /// Returns an error when the location is invalid, when the job names both a base
    /// model and a tuned one, when the name of the model to start from is invalid or
    /// gives another project or location, or when the API returns an unsuccessful
    /// response.
    pub async fn create_in(&self, location: &str, job: &TuningJob) -> Result<TuningJob> {
        let Source { base_model, location: named, .. } = self.source(job)?;
        if let Some(named) = named.filter(|named| !named.eq_ignore_ascii_case(location)) {
            return Err(VertexError::configuration(format!(
                "The job is for {location}, but the model is in {named}"
            )));
        }
        self.jobs().create(location, &TuningJob { base_model, ..job.clone() }).await
    }

    /// Get a job by resource name or ID
    ///
    /// # Errors
    ///
    /// Returns an error when the job cannot be fetched or parsed.
    pub async fn get(&self, job: &str) -> Result<TuningJob> {
        self.jobs().get(job).await
    }

    /// List the jobs in the client's location
    ///
    /// # Errors
    ///
    /// Returns an error when the jobs cannot be fetched or parsed.
    pub async fn list(&self, request: &ListJobsRequest) -> Result<ListTuningJobsResponse> {
        self.list_in(self.client.location(), request).await
    }

    /// List the jobs in another location
    ///
    /// # Errors
    ///
    /// Returns an error when the location is invalid, or the jobs cannot be
    /// fetched or parsed.
    pub async fn list_in(
        &self,
        location: &str,
        request: &ListJobsRequest,
    ) -> Result<ListTuningJobsResponse> {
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

    const fn jobs(&self) -> Jobs<'a> {
        Jobs { client: self.client, collection: "tuningJobs" }
    }
}

/// What the names of the models that a job starts from say.
#[derive(Default)]
struct Source {
    /// The job's base model without surrounding space
    base_model: Option<String>,
    publisher: Option<String>,
    /// Location that a full name gives
    location: Option<String>,
}
