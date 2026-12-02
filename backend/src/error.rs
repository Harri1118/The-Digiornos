use axum::{
    Json,
    extract::rejection::{JsonRejection, PathRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::fmt;

/// Every error leaves the API as `{ "error": "..." }` with a matching status code.
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
    /// For the logs only, never sent: what they show instead of `message` (the underlying error
    /// chain of a 5xx, or a summary where `message` could echo the request back, e.g. a bad body).
    log_as: Option<String>,
    /// A 429's `Retry-After` (seconds).
    retry_after: Option<u64>,
}

pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
            log_as: None,
            retry_after: None,
        }
    }
    /// The same error with a `Retry-After` header (a 429).
    pub fn retry_after(mut self, secs: u64) -> Self {
        self.retry_after = Some(secs);
        self
    }
    /// The same error, logged as `log_as` (see the field) instead of its message.
    pub fn log_as(mut self, log_as: impl Into<String>) -> Self {
        self.log_as = Some(log_as.into());
        self
    }
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, message)
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, message)
    }
}

/// What the logs show: the `log_as` detail if there is one, else the message.
impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.log_as.as_deref().unwrap_or(&self.message))
    }
}

impl ApiError {
    /// Logs it (in the current span, so with the request id): a 5xx at error with the underlying
    /// error, anything else at debug (refusals are the API working, not failing).
    pub fn log(&self) {
        let status = self.status.as_u16();
        if self.status.is_server_error() {
            tracing::error!(status, error = %self, "request failed");
        } else {
            tracing::debug!(status, error = %self, "request refused");
        }
    }

    /// The JSON response, without logging (for refusals that log themselves).
    pub fn response(&self) -> Response {
        let mut response = (self.status, Json(json!({ "error": self.message }))).into_response();
        if let Some(secs) = self.retry_after {
            response
                .headers_mut()
                .insert(axum::http::header::RETRY_AFTER, secs.into());
        }
        response
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        self.log();
        self.response()
    }
}

/// `err` and every `source()` under it, joined with ": " (a source its parent already quotes,
/// like sqlx's "error returned from database: {0}", isn't repeated).
pub fn chain(err: &dyn std::error::Error) -> String {
    let mut text = err.to_string();
    let mut source = err.source();
    while let Some(err) = source {
        let next = err.to_string();
        if !text.ends_with(&next) {
            text = format!("{text}: {next}");
        }
        source = err.source();
    }
    text
}

// Database failures are our fault: the logs get the whole error, the client only that it failed.
impl From<sqlx::Error> for ApiError {
    fn from(err: sqlx::Error) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
            .log_as(format!("database error: {}", chain(&err)))
    }
}

// A malformed or incomplete JSON body is bad input (axum would answer 422 in plain text). Its
// message can quote the body (a password of the wrong type), so the logs only get the kind.
impl From<JsonRejection> for ApiError {
    fn from(rejection: JsonRejection) -> Self {
        let kind = match &rejection {
            JsonRejection::JsonDataError(_) => "a JSON body that doesn't fit",
            JsonRejection::JsonSyntaxError(_) => "a JSON body that doesn't parse",
            JsonRejection::MissingJsonContentType(_) => "no JSON content type",
            _ => "an unreadable body",
        };
        Self::bad_request(rejection.body_text()).log_as(kind)
    }
}

// A malformed path parameter (e.g. a game id that isn't a UUID) is bad input too.
impl From<PathRejection> for ApiError {
    fn from(rejection: PathRejection) -> Self {
        Self::bad_request(rejection.body_text())
    }
}
