pub mod api;
pub mod games;
pub mod player;

pub use api::*;

use std::sync::Arc;

use axum::{
    Router,
    extract::FromRef,
    routing::{get, post},
};
use sqlx::PgPool;

use crate::error::ApiError;
use crate::parcelAPI::ParcelApi;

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

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(root_handler))
        .route("/auth/register", post(player::register::register))
        .route("/auth/login", post(player::login::login))
        .route("/auth/logout", post(player::login::logout))
        .route("/me", get(player::id::me))
        .route("/games", post(games::create).get(games::list))
        .route("/games/{id}", get(games::snapshot))
        .route("/games/{id}/join", post(games::join))
        .route("/games/{id}/start", post(games::start))
        .route(
            "/games/{id}/properties/{bbl}/transfer",
            post(games::transfer),
        )
        .route(
            "/games/{id}/properties/{bbl}/{action}",
            post(games::property_action),
        )
        // unknown routes get the same JSON error shape as everything else
        .fallback(|| async { ApiError::not_found("not found") })
        .with_state(state)
}
