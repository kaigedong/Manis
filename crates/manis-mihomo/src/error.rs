use thiserror::Error;

#[derive(Debug, Error)]
pub enum MihomoError {
    #[error("invalid controller config: {0}")]
    InvalidConfig(String),
    #[error("invalid request path: {0}")]
    InvalidRequestPath(String),
    #[error("invalid HTTP response: {0}")]
    InvalidResponse(String),
    #[error("HTTP response body exceeded {limit} bytes")]
    BodyTooLarge { limit: usize },
    #[error("controller returned HTTP {status_code} {reason}")]
    HttpStatus {
        status_code: u16,
        reason: String,
        body_preview: String,
    },
    #[error("controller I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to parse Mihomo JSON from {endpoint}: {source}")]
    Json {
        endpoint: String,
        #[source]
        source: serde_json::Error,
    },
}
