//! /admin/*: the admin page's routes (logic in src/admin/). Every route takes a `CurrentAccount`
//! (401 without a valid token), then `require_admin` (403 "Admins only." for everyone else and agents).
//! Not player actions, so no MCP tools (the parity test excludes /admin/*).

use axum::{
    Json,
    body::Bytes,
    extract::{
        Path, State,
        rejection::{BytesRejection, JsonRejection},
    },
    http::StatusCode,
};
use sqlx::PgPool;

use crate::admin::{self, AdminProfile, NewProfile, ProfileEdit, Relationship, avatar};
use crate::auth::{CurrentAccount, require_admin};
use crate::error::{ApiError, ApiResult};

/// GET /admin/profiles: every profile (retired ones too), by display name, with relationships.
pub async fn list(
    State(pool): State<PgPool>,
    current: CurrentAccount,
) -> ApiResult<Json<Vec<AdminProfile>>> {
    require_admin(&current.account)?;
    Ok(Json(admin::list(&pool).await?))
}

/// POST /admin/profiles → 201 + the profile.
pub async fn create(
    State(pool): State<PgPool>,
    current: CurrentAccount,
    body: Result<Json<NewProfile>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<AdminProfile>)> {
    require_admin(&current.account)?;
    let Json(new) = body?;
    Ok((StatusCode::CREATED, Json(admin::create(&pool, new).await?)))
}

/// PUT /admin/profiles/{id}: edit any field but the id; `{ "retired": false }` restores.
pub async fn edit(
    State(pool): State<PgPool>,
    current: CurrentAccount,
    Path(id): Path<String>,
    body: Result<Json<ProfileEdit>, JsonRejection>,
) -> ApiResult<Json<AdminProfile>> {
    require_admin(&current.account)?;
    let Json(edit) = body?;
    Ok(Json(admin::edit(&pool, &id, edit).await?))
}

/// DELETE /admin/profiles/{id}: retires the profile (records stay; restore with PUT).
pub async fn retire(
    State(pool): State<PgPool>,
    current: CurrentAccount,
    Path(id): Path<String>,
) -> ApiResult<Json<AdminProfile>> {
    require_admin(&current.account)?;
    Ok(Json(admin::retire(&pool, &id).await?))
}

/// PUT /admin/profiles/{id}/relationships `[{ other_profile_id, attitude }]`: replaces the
/// profile's outgoing relationships.
pub async fn relationships(
    State(pool): State<PgPool>,
    current: CurrentAccount,
    Path(id): Path<String>,
    body: Result<Json<Vec<Relationship>>, JsonRejection>,
) -> ApiResult<Json<AdminProfile>> {
    require_admin(&current.account)?;
    let Json(list) = body?;
    Ok(Json(admin::replace_relationships(&pool, &id, list).await?))
}

/// POST /admin/profiles/{id}/avatar, body = the image file (JPG, PNG or WebP, ≤ 2 MB; the type
/// comes from the bytes). Returns the profile, whose `avatar` is now the served picture's path.
pub async fn upload_avatar(
    State(pool): State<PgPool>,
    current: CurrentAccount,
    Path(id): Path<String>,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<AdminProfile>> {
    require_admin(&current.account)?;
    let bytes = body.map_err(|rejection| {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            avatar::too_large()
        } else {
            ApiError::bad_request(rejection.body_text())
        }
    })?;
    admin::get(&pool, &id).await?; // 404 before storing anything
    avatar::store(&pool, &id, &bytes).await?;
    Ok(Json(admin::get(&pool, &id).await?))
}
