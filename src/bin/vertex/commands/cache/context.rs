use anyhow::Result;
use threatflux_vertex_rust_sdk::{
    cache::CacheApi,
    client::VertexClient,
    config::{Config, DEFAULT_MODEL},
    model_descriptor::ModelDescriptor,
};

pub struct CacheContext {
    client: VertexClient,
}

impl CacheContext {
    pub async fn new() -> Result<Self> {
        let config = Config::from_env()?;
        let client = VertexClient::new(config).await?;
        Ok(Self { client })
    }

    /// The location that holds caches for the default model.
    pub fn default_location(&self) -> Result<String> {
        let context = self.client.context_for_model(&ModelDescriptor::parse(DEFAULT_MODEL)?);
        let location = context.resource_path.split('/').nth(3);
        Ok(location.unwrap_or_else(|| self.client.location()).to_string())
    }

    pub fn api(&self) -> CacheApi<'_> {
        self.client.cache()
    }
}
