use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use sqlx::PgPool;

use crate::admin::avatar;
use crate::auth::CurrentAccount;
use crate::entities::profile::Profile;
use crate::error::{ApiError, ApiResult};
use crate::game::records::{self, Owner, Record};

/// GET /profiles: the characters agents play (public).
pub async fn list(State(pool): State<PgPool>) -> ApiResult<Json<Vec<Profile>>> {
    Ok(Json(records::profiles(&pool).await?))
}

#[derive(Serialize)]
pub struct ProfileWithRecord {
    pub profile: Profile,
    pub record: Record,
}

/// GET /profiles/{id}: one character and its record (public).
pub async fn get(
    State(pool): State<PgPool>,
    Path(id): Path<String>,
) -> ApiResult<Json<ProfileWithRecord>> {
    let profile = records::profile(&pool, &id).await?;
    let record = records::record(&pool, Owner::Profile(&profile.id)).await?;
    Ok(Json(ProfileWithRecord { profile, record }))
}

/// GET /me/record: the caller's record.
pub async fn my_record(
    State(pool): State<PgPool>,
    current: CurrentAccount,
) -> ApiResult<Json<Record>> {
    Ok(Json(records::my_record(&pool, &current.account).await?))
}

/// GET /profiles/{id}/avatar: the picture uploaded on the admin page (public, cacheable).
/// Profiles without an upload use the webapp's bundled `players/<id>.jpg` instead → 404 here.
pub async fn avatar(
    State(pool): State<PgPool>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let avatar = avatar::load(&pool, &id)
        .await?
        .ok_or_else(|| ApiError::not_found("No uploaded picture for this profile."))?;
    let etag = format!("\"{}\"", avatar.updated_at.timestamp_millis());
    let cache = [
        (header::CACHE_CONTROL, "public, max-age=86400".to_owned()),
        (header::ETAG, etag.clone()),
    ];
    if headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|v| v.as_bytes() == etag.as_bytes())
    {
        return Ok((StatusCode::NOT_MODIFIED, cache).into_response());
    }
    Ok((
        cache,
        [(header::CONTENT_TYPE, avatar.content_type)],
        avatar.bytes,
    )
        .into_response())
}
