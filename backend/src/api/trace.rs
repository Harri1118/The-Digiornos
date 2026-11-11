//! One log line per HTTP request (tasks/backend-plan.md, "Logging"), and a request id.
//!
//! `x-request-id`: kept from the request if the client sent one, else a new UUID; returned on the
//! response and put on the `request` span, so every line logged while handling it carries it.
//! The span holds the method, the matched route *template* (`/games/{id}/live`, never the raw URI:
//! the WebSocket's `?token=` must not reach the logs), the request id, and the caller's account
//! once `CurrentAccount` / the MCP resolve it (`logging::record_account`). No headers, no bodies.

use std::time::Duration;

use axum::Router;
use axum::extract::MatchedPath;
use axum::http::{HeaderName, Request, Response};
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::trace::{OnResponse, TraceLayer};
use tracing::Span;
use tracing::field::Empty;

use crate::logging::ms;

pub const REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

/// Put on a response (as an `Extension`) to log it at debug instead: the health check, which
/// Railway calls all the time, and refusals that log themselves (the MCP switch's 503).
#[derive(Clone, Copy)]
pub struct Quiet;

/// Wraps every route (and the fallback). `Router::layer` runs after routing, which is what makes
/// the matched route template available to the span.
pub fn layer(router: Router) -> Router {
    // The last layer added runs first: set the id, then open the span, then copy the id onto the response.
    router
        .layer(PropagateRequestIdLayer::new(REQUEST_ID))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(make_span)
                .on_request(())
                .on_response(LogResponse)
                .on_body_chunk(())
                .on_eos(())
                .on_failure(()), // LogResponse logs 5xx itself
        )
        .layer(SetRequestIdLayer::new(REQUEST_ID, MakeRequestUuid))
}

fn make_span<B>(request: &Request<B>) -> Span {
    let route = request.extensions().get::<MatchedPath>();
    let request_id = request
        .headers()
        .get(REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let span = tracing::info_span!(
        "request",
        method = %request.method(),
        route = route.map_or("(unmatched)", MatchedPath::as_str),
        path = Empty, // unmatched only: the path without its query string
        request_id,
        account_id = Empty,
        profile = Empty,
    );
    if route.is_none() {
        span.record("path", request.uri().path());
    }
    span
}

/// The request's line, when its response starts: 5xx at error, everything else at info (4xx are
/// players' everyday "not now" answers: 401, 409, 429), `Quiet` ones at debug.
#[derive(Clone, Copy)]
struct LogResponse;

impl<B> OnResponse<B> for LogResponse {
    fn on_response(self, response: &Response<B>, latency: Duration, _span: &Span) {
        let status = response.status();
        let (status, latency_ms) = (status.as_u16(), ms(latency));
        if response.extensions().get::<Quiet>().is_some() {
            tracing::debug!(status, latency_ms, "request");
        } else if (500..600).contains(&status) {
            tracing::error!(status, latency_ms, "request");
        } else {
            tracing::info!(status, latency_ms, "request");
        }
    }
}
