//! What batch prediction jobs and tuning jobs have in common.

use crate::cache::{check_status, decode};
use crate::client::{with_page_query, VertexClient};
use crate::error::{Result, VertexError};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// State of a long-running job
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum JobState {
    /// The service reported no state
    #[default]
    #[serde(rename = "JOB_STATE_UNSPECIFIED")]
    Unspecified,
    /// The job was created and has not started
    #[serde(rename = "JOB_STATE_QUEUED")]
    Queued,
    /// The service is preparing the job
    #[serde(rename = "JOB_STATE_PENDING")]
    Pending,
    /// The job is in progress
    #[serde(rename = "JOB_STATE_RUNNING")]
    Running,
    /// The job completed
    #[serde(rename = "JOB_STATE_SUCCEEDED")]
    Succeeded,
    /// The job failed
    #[serde(rename = "JOB_STATE_FAILED")]
    Failed,
    /// The job is being cancelled and may still complete or fail
    #[serde(rename = "JOB_STATE_CANCELLING")]
    Cancelling,
    /// The job was cancelled
    #[serde(rename = "JOB_STATE_CANCELLED")]
    Cancelled,
    /// The job was stopped and can be resumed
    #[serde(rename = "JOB_STATE_PAUSED")]
    Paused,
    /// The job ran out of time
    #[serde(rename = "JOB_STATE_EXPIRED")]
    Expired,
    /// The job is being updated and keeps its earlier state afterwards
    #[serde(rename = "JOB_STATE_UPDATING")]
    Updating,
    /// The job completed, and some of its results are missing
    #[serde(rename = "JOB_STATE_PARTIALLY_SUCCEEDED")]
    PartiallySucceeded,
    /// A state that this version does not know
    #[serde(untagged)]
    Other(String),
}

impl JobState {
    /// Whether the job has ended, with or without results
    ///
    /// `false` for a state that this version does not know.
    #[must_use]
    pub const fn is_finished(&self) -> bool {
        matches!(
            self,
            Self::Succeeded
                | Self::PartiallySucceeded
                | Self::Failed
                | Self::Cancelled
                | Self::Expired
        )
    }

    pub(crate) const fn is_unspecified(&self) -> bool {
        matches!(self, Self::Unspecified)
    }
}

/// Why a job, or a part of it, failed
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct JobError {
    /// `google.rpc.Code` number
    pub code: i32,
    /// Message for developers, in English
    pub message: String,
    /// Further details, each with its own `@type`
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<Value>,
}

/// Which page of jobs to list
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListJobsRequest {
    /// Most jobs to return in one page
    pub page_size: Option<i32>,
    /// `next_page_token` of the page before
    pub page_token: Option<String>,
    /// Standard list filter, such as `state="JOB_STATE_SUCCEEDED"`
    pub filter: Option<String>,
}

impl ListJobsRequest {
    /// List the first page with the service's page size
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set how many jobs a page holds at most
    #[must_use]
    pub const fn with_page_size(mut self, page_size: i32) -> Self {
        self.page_size = Some(page_size);
        self
    }

    /// Continue after an earlier page
    #[must_use]
    pub fn with_page_token<S: Into<String>>(mut self, page_token: S) -> Self {
        self.page_token = Some(page_token.into());
        self
    }

    /// List only the jobs that match a filter
    #[must_use]
    pub fn with_filter<S: Into<String>>(mut self, filter: S) -> Self {
        self.filter = Some(filter.into());
        self
    }
}

/// The calls that every kind of job answers.
pub(crate) struct Jobs<'a> {
    pub client: &'a VertexClient,
    /// Name of the collection in URLs, such as `tuningJobs`.
    pub collection: &'static str,
}

impl Jobs<'_> {
    pub async fn create<T: Serialize + DeserializeOwned + Sync>(
        &self,
        location: &str,
        job: &T,
    ) -> Result<T> {
        let url = self.client.collection_url("v1", location, self.collection)?;
        // A second POST would start, and bill, a second job. Leave retry
        // decisions to the caller.
        let request = self.client.http_client().post(url).json(job);
        let response = self.client.authorize(request).await?.send().await?;
        decode(response, "create job").await
    }

    pub async fn get<T: DeserializeOwned>(&self, job: &str) -> Result<T> {
        let url = self.url(job)?;
        let response = self.client.make_authenticated_get_request(&url).await?;
        decode(response, &format!("get job {job}")).await
    }

    pub async fn list<T: DeserializeOwned>(
        &self,
        location: &str,
        request: &ListJobsRequest,
    ) -> Result<T> {
        let url = self.client.collection_url("v1", location, self.collection)?;
        let mut url = with_page_query(&url, request.page_size, request.page_token.as_deref())?;
        if let Some(filter) = &request.filter {
            let query = [("filter", filter)];
            url = reqwest::Url::parse_with_params(&url, query)
                .map_err(|err| VertexError::configuration(format!("Invalid request URL: {err}")))?
                .into();
        }
        let response = self.client.make_authenticated_get_request(&url).await?;
        decode(response, "list jobs").await
    }

    pub async fn cancel(&self, job: &str) -> Result<()> {
        let url = format!("{}:cancel", self.url(job)?);
        let response = self.client.make_authenticated_request(&url, &json!({})).await?;
        check_status(response, &format!("cancel job {job}")).await.map(drop)
    }

    pub fn url(&self, job: &str) -> Result<String> {
        self.client.resource_url("v1", self.collection, job)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_tell_whether_the_job_has_ended() {
        for (name, finished) in [
            ("JOB_STATE_UNSPECIFIED", false),
            ("JOB_STATE_QUEUED", false),
            ("JOB_STATE_PENDING", false),
            ("JOB_STATE_RUNNING", false),
            ("JOB_STATE_SUCCEEDED", true),
            ("JOB_STATE_FAILED", true),
            ("JOB_STATE_CANCELLING", false),
            ("JOB_STATE_CANCELLED", true),
            ("JOB_STATE_PAUSED", false),
            ("JOB_STATE_EXPIRED", true),
            ("JOB_STATE_UPDATING", false),
            ("JOB_STATE_PARTIALLY_SUCCEEDED", true),
        ] {
            let state: JobState = serde_json::from_value(json!(name)).unwrap();
            assert!(!matches!(state, JobState::Other(_)), "{name}");
            assert_eq!(state.is_finished(), finished, "{name}");
            assert_eq!(serde_json::to_value(state).unwrap(), name);
        }
        let new: JobState = serde_json::from_value(json!("JOB_STATE_NEW")).unwrap();
        assert_eq!(new, JobState::Other("JOB_STATE_NEW".into()));
        assert!(!new.is_finished());
    }
}
