use axum::{
    Json,
    extract::{Path, State},
};
use serde::Serialize;
use sqlx::PgPool;

use crate::auth::CurrentAccount;
use crate::entities::profile::Profile;
use crate::error::ApiResult;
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
