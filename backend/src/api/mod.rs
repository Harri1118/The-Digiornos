pub mod api;
pub mod player;

pub use api::*;

use axum::{
    Router,
    routing::{get, post},
};
use sqlx::PgPool;

use crate::error::ApiError;

pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/", get(root_handler))
        .route("/auth/register", post(player::register::register))
        .route("/auth/login", post(player::login::login))
        .route("/auth/logout", post(player::login::logout))
        .route("/me", get(player::id::me))
        // unknown routes get the same JSON error shape as everything else
        .fallback(|| async { ApiError::not_found("not found") })
        .with_state(pool)
}
