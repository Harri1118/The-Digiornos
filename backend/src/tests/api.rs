//! The HTTP layer: CORS for the webapp.

use std::sync::Arc;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use tower::ServiceExt;

use crate::api::{self, AppState};
use crate::parcel_api::fake::FakeParcels;
use crate::tests::test_pool;

/// Sends a request with an Origin header through the router + a CORS layer; returns the response headers.
async fn with_origin(
    cors: Option<&str>,
    method: Method,
    origin: &str,
) -> (StatusCode, axum::http::HeaderMap) {
    let app = api::router(AppState {
        pool: test_pool().await,
        parcels: Arc::new(FakeParcels::new()),
        guard: crate::limits::Guard::off(),
    })
    .layer(api::cors(cors));
    let mut req = Request::builder()
        .method(method.clone())
        .uri("/games")
        .header(header::ORIGIN, origin);
    if method == Method::OPTIONS {
        req = req
            .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
            .header(
                header::ACCESS_CONTROL_REQUEST_HEADERS,
                "authorization,content-type",
            );
    }
    let res = app.oneshot(req.body(Body::empty()).unwrap()).await.unwrap();
    (res.status(), res.headers().clone())
}

#[tokio::test]
async fn cors_preflight_allows_the_webapp() {
    let (status, h) = with_origin(None, Method::OPTIONS, "http://localhost:3000").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(h[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    let methods = h[header::ACCESS_CONTROL_ALLOW_METHODS]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(
        methods.contains("POST") && methods.contains("GET"),
        "{methods}"
    );
    let headers = h[header::ACCESS_CONTROL_ALLOW_HEADERS]
        .to_str()
        .unwrap()
        .to_lowercase();
    assert!(
        headers.contains("authorization") && headers.contains("content-type"),
        "{headers}"
    );

    // A list: listed origins are echoed back, others get no CORS headers.
    let list = Some("http://localhost:3000, https://digiornos.up.railway.app/, not a url\u{7f}");
    let (_, h) = with_origin(list, Method::OPTIONS, "https://digiornos.up.railway.app").await;
    assert_eq!(
        h[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "https://digiornos.up.railway.app"
    );
    let (_, h) = with_origin(list, Method::GET, "http://localhost:3000").await;
    assert_eq!(
        h[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "http://localhost:3000",
        "actual requests too"
    );
    let (_, h) = with_origin(list, Method::OPTIONS, "https://evil.example").await;
    assert!(h.get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
}
