//! Uploaded profile pictures. The bytes live in Postgres (`profile_avatar`) for now; `store` and
//! `load` are the only code that knows where, so moving to S3 later changes this file only.

use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::error::{ApiError, ApiResult};

pub const MAX_BYTES: usize = 2 * 1024 * 1024;

pub struct Avatar {
    pub content_type: &'static str,
    pub bytes: Vec<u8>,
    pub updated_at: DateTime<Utc>,
}

/// The image type, from the file's first bytes (not the client's Content-Type).
pub fn sniff(bytes: &[u8]) -> ApiResult<&'static str> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Ok("image/jpeg"),
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, ..] => Ok("image/png"),
        _ if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") => Ok("image/webp"),
        _ => Err(ApiError::bad_request(
            "Pictures must be JPG, PNG or WebP files.",
        )),
    }
}

/// Checks and saves a profile's picture, and points `profile.avatar` at it. Returns the new
/// `avatar`: `/profiles/<id>/avatar?v=<version>` (the version changes on every upload, so caches refresh).
pub async fn store(pool: &PgPool, profile_id: &str, bytes: &[u8]) -> ApiResult<String> {
    if bytes.len() > MAX_BYTES {
        return Err(too_large());
    }
    let content_type = sniff(bytes)?;
    let mut tx = pool.begin().await?;
    let updated_at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO profile_avatar (profile_id, content_type, bytes) VALUES ($1, $2, $3) \
         ON CONFLICT (profile_id) DO UPDATE SET content_type = $2, bytes = $3, updated_at = now() \
         RETURNING updated_at",
    )
    .bind(profile_id)
    .bind(content_type)
    .bind(bytes)
    .fetch_one(&mut *tx)
    .await?;
    let avatar = format!(
        "/profiles/{profile_id}/avatar?v={}",
        updated_at.timestamp_millis()
    );
    sqlx::query("UPDATE profile SET avatar = $2 WHERE id = $1")
        .bind(profile_id)
        .bind(&avatar)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(avatar)
}

/// A profile's uploaded picture, if it has one.
pub async fn load(pool: &PgPool, profile_id: &str) -> ApiResult<Option<Avatar>> {
    let row: Option<(String, Vec<u8>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT content_type, bytes, updated_at FROM profile_avatar WHERE profile_id = $1",
    )
    .bind(profile_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(content_type, bytes, updated_at)| Avatar {
        // the table's CHECK allows only these three
        content_type: match content_type.as_str() {
            "image/png" => "image/png",
            "image/webp" => "image/webp",
            _ => "image/jpeg",
        },
        bytes,
        updated_at,
    }))
}

pub fn too_large() -> ApiError {
    ApiError::new(
        axum::http::StatusCode::PAYLOAD_TOO_LARGE,
        "Pictures must be 2 MB or smaller.",
    )
}

#[cfg(test)]
mod tests {
    use super::sniff;

    #[test]
    fn sniffs_jpg_png_webp_only() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]).unwrap(), "image/jpeg");
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\nrest").unwrap(), "image/png");
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 ").unwrap(), "image/webp");
        assert!(sniff(b"GIF89a").is_err());
        assert!(sniff(b"").is_err());
    }
}
