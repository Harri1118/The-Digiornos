//! Admin: editing the characters (profiles) directly. Admin routes aren't player actions, so they
//! have no MCP tools. Profiles are retired, never deleted: placements and agent accounts point at them.

pub mod avatar;

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::entities::profile::Profile;
use crate::error::{ApiError, ApiResult};

pub const MAX_ID: usize = 40;
pub const MAX_DISPLAY_NAME: usize = 60;
pub const MAX_QUOTES: usize = 10;

/// A profile with everything the admin page edits.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct AdminProfile {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub profile: Profile,
    pub retired: bool,
    pub retired_at: Option<DateTime<Utc>>,
    #[sqlx(skip)]
    pub relationships: Vec<Relationship>,
}

/// How this character feels about another one (written for the agent playing `profile_id`).
#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct Relationship {
    pub other_profile_id: String,
    pub attitude: String,
}

/// POST /admin/profiles.
#[derive(Debug, Deserialize)]
pub struct NewProfile {
    pub id: String,
    pub display_name: String,
    pub persona: String,
    pub voice: String,
    pub playstyle: String,
    #[serde(default)]
    pub sample_lines: Vec<String>,
    #[serde(default)]
    pub reference_quotes: Vec<String>,
}

/// PUT /admin/profiles/{id}: only the fields that are present change. `retired: false` restores.
#[derive(Debug, Default, Deserialize)]
pub struct ProfileEdit {
    pub id: Option<String>, // only to refuse a change with a clear message
    pub display_name: Option<String>,
    pub persona: Option<String>,
    pub voice: Option<String>,
    pub playstyle: Option<String>,
    pub sample_lines: Option<Vec<String>>,
    pub reference_quotes: Option<Vec<String>>,
    pub retired: Option<bool>,
}

/// `SELECT … FROM profile` for an `AdminProfile` (a macro: sqlx only takes `&'static str`, see `account_columns!`).
macro_rules! select_profile {
    () => {
        "SELECT id, display_name, avatar, persona, voice, playstyle, sample_lines, reference_quotes, wins, \
         retired_at IS NOT NULL AS retired, retired_at FROM profile"
    };
}

/// Every profile, retired ones included, by display name, with their outgoing relationships.
pub async fn list(pool: &PgPool) -> ApiResult<Vec<AdminProfile>> {
    let mut profiles: Vec<AdminProfile> =
        sqlx::query_as(concat!(select_profile!(), " ORDER BY display_name, id"))
            .fetch_all(pool)
            .await?;
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT r.profile_id, r.other_profile_id, r.attitude FROM profile_relationship r \
         JOIN profile p ON p.id = r.other_profile_id ORDER BY p.display_name",
    )
    .fetch_all(pool)
    .await?;
    let mut by_profile: HashMap<String, Vec<Relationship>> = HashMap::new();
    for (profile_id, other_profile_id, attitude) in rows {
        by_profile
            .entry(profile_id)
            .or_default()
            .push(Relationship {
                other_profile_id,
                attitude,
            });
    }
    for p in &mut profiles {
        p.relationships = by_profile.remove(&p.profile.id).unwrap_or_default();
    }
    Ok(profiles)
}

pub async fn get(pool: &PgPool, id: &str) -> ApiResult<AdminProfile> {
    let mut profile: AdminProfile = sqlx::query_as(concat!(select_profile!(), " WHERE id = $1"))
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("No profile with id \"{id}\".")))?;
    profile.relationships = sqlx::query_as(
        "SELECT r.other_profile_id, r.attitude FROM profile_relationship r \
         JOIN profile p ON p.id = r.other_profile_id WHERE r.profile_id = $1 ORDER BY p.display_name",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;
    Ok(profile)
}

pub async fn create(pool: &PgPool, new: NewProfile) -> ApiResult<AdminProfile> {
    let id = new.id.trim();
    check_id(id)?;
    let display_name = check_display_name(&new.display_name)?;
    let persona = check_text("persona", &new.persona)?;
    let voice = check_text("voice", &new.voice)?;
    let playstyle = check_text("playstyle", &new.playstyle)?;
    let sample_lines = check_lines("sample_lines", "line", new.sample_lines, None)?;
    let reference_quotes = check_lines(
        "reference_quotes",
        "quote",
        new.reference_quotes,
        Some(MAX_QUOTES),
    )?;
    sqlx::query(
        "INSERT INTO profile (id, display_name, avatar, persona, voice, playstyle, sample_lines, reference_quotes) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(&display_name)
    .bind(format!("players/{id}.jpg")) // the bundled-picture path; an upload replaces it
    .bind(persona)
    .bind(voice)
    .bind(playstyle)
    .bind(&sample_lines)
    .bind(&reference_quotes)
    .execute(pool)
    .await
    .map_err(|err| unique_violation(err, id, &display_name))?;
    get(pool, id).await
}

pub async fn edit(pool: &PgPool, id: &str, edit: ProfileEdit) -> ApiResult<AdminProfile> {
    let current = get(pool, id).await?;
    if edit.id.as_deref().is_some_and(|new| new.trim() != id) {
        return Err(ApiError::bad_request(
            "A profile's id can't be changed (agents and records use it). Create a new profile instead.",
        ));
    }
    let display_name = match &edit.display_name {
        Some(name) => check_display_name(name)?,
        None => current.profile.display_name,
    };
    let persona = opt_text("persona", edit.persona)?.unwrap_or(current.profile.persona);
    let voice = opt_text("voice", edit.voice)?.unwrap_or(current.profile.voice);
    let playstyle = opt_text("playstyle", edit.playstyle)?.unwrap_or(current.profile.playstyle);
    let sample_lines = match edit.sample_lines {
        Some(lines) => check_lines("sample_lines", "line", lines, None)?,
        None => current.profile.sample_lines,
    };
    let reference_quotes = match edit.reference_quotes {
        Some(quotes) => check_lines("reference_quotes", "quote", quotes, Some(MAX_QUOTES))?,
        None => current.profile.reference_quotes,
    };
    sqlx::query(
        "UPDATE profile SET display_name = $2, persona = $3, voice = $4, playstyle = $5, sample_lines = $6, \
            reference_quotes = $7, \
            retired_at = CASE WHEN $8::boolean IS NULL THEN retired_at \
                              WHEN $8 THEN coalesce(retired_at, now()) ELSE NULL END \
         WHERE id = $1",
    )
    .bind(id)
    .bind(&display_name)
    .bind(persona)
    .bind(voice)
    .bind(playstyle)
    .bind(&sample_lines)
    .bind(&reference_quotes)
    .bind(edit.retired)
    .execute(pool)
    .await
    .map_err(|err| unique_violation(err, id, &display_name))?;
    get(pool, id).await
}

/// DELETE /admin/profiles/{id}: retire (hidden from new agents; records and running games untouched).
pub async fn retire(pool: &PgPool, id: &str) -> ApiResult<AdminProfile> {
    edit(
        pool,
        id,
        ProfileEdit {
            retired: Some(true),
            ..Default::default()
        },
    )
    .await
}

/// Replaces the profile's outgoing relationships with `list` (one transaction).
pub async fn replace_relationships(
    pool: &PgPool,
    id: &str,
    list: Vec<Relationship>,
) -> ApiResult<AdminProfile> {
    get(pool, id).await?; // 404 first
    let mut seen = Vec::new();
    let mut rows = Vec::new();
    for (i, rel) in list.into_iter().enumerate() {
        let n = i + 1;
        let other = rel.other_profile_id.trim().to_owned();
        if other.is_empty() {
            return Err(ApiError::bad_request(format!(
                "Relationship {n}: pick the other character."
            )));
        }
        if other == id {
            return Err(ApiError::bad_request(format!(
                "Relationship {n}: a character can't have a relationship with itself."
            )));
        }
        if seen.contains(&other) {
            return Err(ApiError::bad_request(format!(
                "Relationship {n}: \"{other}\" is listed twice; keep one."
            )));
        }
        let attitude = rel.attitude.trim();
        if attitude.is_empty() {
            return Err(ApiError::bad_request(format!(
                "Relationship {n} (\"{other}\"): the attitude must not be empty."
            )));
        }
        seen.push(other.clone());
        rows.push((other, attitude.to_owned()));
    }
    let known: Vec<String> = sqlx::query_scalar("SELECT id FROM profile WHERE id = ANY($1)")
        .bind(&seen)
        .fetch_all(pool)
        .await?;
    if let Some(unknown) = seen.iter().find(|other| !known.contains(other)) {
        return Err(ApiError::bad_request(format!(
            "No profile with id \"{unknown}\"."
        )));
    }

    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM profile_relationship WHERE profile_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for (other, attitude) in &rows {
        sqlx::query(
            "INSERT INTO profile_relationship (profile_id, other_profile_id, attitude) VALUES ($1, $2, $3)",
        )
        .bind(id)
        .bind(other)
        .bind(attitude)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    get(pool, id).await
}

// ---- validation ----

fn check_id(id: &str) -> ApiResult<()> {
    let kebab = !id.is_empty()
        && id.len() <= MAX_ID
        && id.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        });
    if kebab {
        Ok(())
    } else {
        Err(ApiError::bad_request(format!(
            "id must be kebab-case: lowercase letters and digits joined by single dashes, e.g. \"tony-soprano\" \
             (at most {MAX_ID} characters). It can't be changed later."
        )))
    }
}

fn check_display_name(name: &str) -> ApiResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_DISPLAY_NAME {
        return Err(ApiError::bad_request(format!(
            "display_name must be 1-{MAX_DISPLAY_NAME} characters."
        )));
    }
    Ok(name.to_owned())
}

fn check_text(field: &str, text: &str) -> ApiResult<String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(ApiError::bad_request(format!("{field} must not be empty.")));
    }
    Ok(text.to_owned())
}

fn opt_text(field: &str, text: Option<String>) -> ApiResult<Option<String>> {
    text.map(|t| check_text(field, &t)).transpose()
}

/// Trims each entry and drops blank ones; each must be one line, and there may be at most `max`.
fn check_lines(
    field: &str,
    what: &str,
    lines: Vec<String>,
    max: Option<usize>,
) -> ApiResult<Vec<String>> {
    let lines: Vec<String> = lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    if let Some(max) = max.filter(|max| lines.len() > *max) {
        return Err(ApiError::bad_request(format!(
            "{field}: at most {max} (got {}).",
            lines.len()
        )));
    }
    if let Some(i) = lines.iter().position(|line| line.contains(['\n', '\r'])) {
        return Err(ApiError::bad_request(format!(
            "{field}: {what} {} must be one line.",
            i + 1
        )));
    }
    Ok(lines)
}

fn unique_violation(err: sqlx::Error, id: &str, display_name: &str) -> ApiError {
    match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            if db.constraint() == Some("profile_display_name_key") {
                ApiError::conflict(format!(
                    "Another profile is already called \"{display_name}\"."
                ))
            } else {
                ApiError::conflict(format!("A profile with id \"{id}\" already exists."))
            }
        }
        _ => err.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_kebab_case() {
        for ok in ["tony-soprano", "a", "carmine-lupertazzi-jr", "agent-47"] {
            assert!(check_id(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "Tony",
            "tony_soprano",
            "-tony",
            "tony-",
            "tony--soprano",
            "tony soprano",
            &"a".repeat(41),
        ] {
            assert!(check_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn lines_are_trimmed_and_checked() {
        let lines = check_lines(
            "q",
            "quote",
            vec![" a ".into(), "".into(), "b".into()],
            Some(2),
        );
        assert_eq!(lines.unwrap(), ["a", "b"]);
        let err = check_lines("q", "quote", vec!["a".into(), "b\nc".into()], None).unwrap_err();
        assert_eq!(err.message, "q: quote 2 must be one line.");
        let err = check_lines("q", "quote", vec!["a".into(); 3], Some(2)).unwrap_err();
        assert_eq!(err.message, "q: at most 2 (got 3).");
    }
}
