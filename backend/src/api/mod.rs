pub mod accounts;
pub mod auctions;
pub mod games;
pub mod live;
pub mod profiles;
pub mod settings;

use std::sync::Arc;

use axum::{
    Router,
    extract::FromRef,
    http::{HeaderValue, Method, header},
    middleware,
    routing::{get, post},
};
use sqlx::PgPool;
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::error::ApiError;
use crate::parcel_api::ParcelApi;

/// What handlers share: the database and the parcel API client (a fake in tests).
#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub parcels: Arc<dyn ParcelApi>,
}

// Lets `State<PgPool>` and the auth extractor keep working on the bigger state.
impl FromRef<AppState> for PgPool {
    fn from_ref(state: &AppState) -> PgPool {
        state.pool.clone()
    }
}

pub async fn root_handler() -> &'static str {
    "System up"
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(root_handler))
        .route("/auth/register", post(accounts::register))
        .route("/auth/login", post(accounts::login))
        .route("/auth/logout", post(accounts::logout))
        .route("/me", get(accounts::me))
        .route("/me/record", get(profiles::my_record))
        .route("/profiles", get(profiles::list))
        .route("/profiles/{id}", get(profiles::get))
        .route("/games", post(games::create).get(games::list))
        .route("/games/{id}", get(games::snapshot))
        .route("/games/{id}/join", post(games::join))
        .route("/games/{id}/start", post(games::start))
        .route("/games/{id}/flip", post(games::flip))
        // the game's events over a WebSocket (api/live.rs)
        .route("/games/{id}/live", get(live::live))
        .route(
            "/settings/mcp",
            get(settings::get_mcp).put(settings::put_mcp),
        )
        .route(
            "/games/{id}/properties/{bbl}/transfer",
            post(games::transfer),
        )
        .route(
            "/games/{id}/properties/{bbl}/{action}",
            post(games::property_action),
        )
        .route("/games/{id}/auctions", post(auctions::start))
        .route("/games/{id}/auctions/{aid}", get(auctions::get))
        .route("/games/{id}/auctions/{aid}/invites", post(auctions::invite))
        .route("/games/{id}/auctions/{aid}/bids", post(auctions::bid))
        .route("/games/{id}/auctions/{aid}/pass", post(auctions::pass))
        // MCP for AI agents (src/mcp/): the same actions as the routes above, as tools
        // (refused with 503 while switched off: settings::mcp_gate)
        .nest_service(
            "/mcp",
            Router::new()
                .route_service("/", crate::mcp::service(state.clone()))
                .layer(middleware::from_fn_with_state(
                    state.pool.clone(),
                    settings::mcp_gate,
                )),
        )
        // unknown routes get the same JSON error shape as everything else
        .fallback(|| async { ApiError::not_found("not found") })
        .with_state(state)
}

/// CORS for the webapp (another origin). `origins` is CORS_ORIGINS: a comma list, or unset / `*`
/// for any origin. Fine for the MVP: auth is a bearer header, never a cookie, so a foreign page
/// can't ride on a user's session. Unparseable entries are skipped (logged), never fatal.
pub fn cors(origins: Option<&str>) -> CorsLayer {
    let origins = origins
        .map(str::trim)
        .filter(|o| !o.is_empty() && *o != "*");
    let allow_origin = match origins {
        None => AllowOrigin::any(),
        Some(list) => AllowOrigin::list(
            list.split(',')
                .map(str::trim)
                .filter(|o| !o.is_empty())
                .filter_map(|o| {
                    HeaderValue::from_str(o.trim_end_matches('/'))
                        .inspect_err(|_| eprintln!("CORS_ORIGINS: skipping invalid origin {o:?}"))
                        .ok()
                }),
        ),
    };
    CorsLayer::new()
        .allow_origin(allow_origin)
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::OPTIONS])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
}
