#[derive(Debug, thiserror::Error)]
pub enum AnalyticsError {
    #[error("analytics storage {0} is not supported, only local directories and s3:// are")]
    UnsupportedUri(String),
    #[error("analytics storage {0} needs S3_ENDPOINT, S3_BUCKET, S3_ACCESS_KEY and S3_SECRET_KEY")]
    MissingS3Settings(String),
    #[error("analytics object store failed: {0}")]
    Store(#[from] object_store_datafusion::Error),
    #[error("analytics io failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("parquet write failed: {0}")]
    Parquet(#[from] parquet::errors::ParquetError),
    #[error("arrow failed: {0}")]
    Arrow(#[from] arrow_schema::ArrowError),
    #[error("analytics query failed: {0}")]
    Query(#[from] datafusion::error::DataFusionError),
    #[error("event payload is malformed: {0}")]
    Payload(#[from] serde_json::Error),
    #[error("analytics result is malformed: {0}")]
    Result(String),
}
