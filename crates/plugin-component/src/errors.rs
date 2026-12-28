#[derive(Debug, thiserror::Error)]
pub enum PluginHandleError {
    #[error("Could not run HTTP handler: {0:#}")]
    Runtime(#[from] wasmtime::Error),

    #[error("Plugin returned error code: {0:?}")]
    ErrorCode(#[from] wasmtime_wasi_http::p3::bindings::http::types::ErrorCode),

    #[error("HTTP request processing failed: {0}")]
    Http(#[from] wasmtime_wasi_http::Error),

    #[error("Invalid plugin request path")]
    InvalidPath,

    #[error("Plugin returned no response")]
    NoResponse,

    #[error("Could not join tokio task: {0}")]
    TaskJoin(#[from] tokio::task::JoinError),
}
