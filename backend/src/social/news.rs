//! News (contract §5): the snapshot's latest 15, the whole log by page ("View all news"), and
//! each player's Clear mark. Actions write news through `game::post_news`.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{begin, emit_to, member, page_limit};
use crate::entities::account::Account;
use crate::error::ApiResult;

pub const SNAPSHOT_NEWS: i64 = 15;

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct NewsItem {
    pub id: i64,
    pub kind: String,
    pub text: String,
    pub actor_player_id: Option<Uuid>,
    pub bbl: Option<i64>,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct NewsPage {
    pub news: Vec<NewsItem>,
    pub next_before: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct Cleared {
    pub news_cleared_through: i64,
}

async fn before(
    conn: &mut PgConnection,
    game_id: Uuid,
    before: Option<i64>,
    limit: i64,
) -> ApiResult<Vec<NewsItem>> {
    let mut items: Vec<NewsItem> = sqlx::query_as(
        "SELECT id, kind, text, actor_player_id, bbl, at FROM news_item \
         WHERE game_id = $1 AND ($2::bigint IS NULL OR id < $2) ORDER BY id DESC LIMIT $3",
    )
    .bind(game_id)
    .bind(before)
    .bind(limit)
    .fetch_all(conn)
    .await?;
    items.reverse();
    Ok(items)
}

/// The latest `n` items, oldest → newest.
pub async fn latest(conn: &mut PgConnection, game_id: Uuid, n: i64) -> ApiResult<Vec<NewsItem>> {
    before(conn, game_id, None, n).await
}

/// GET /games/:id/news?before=&limit=
pub async fn page(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    cursor: Option<i64>,
    limit: Option<i64>,
) -> ApiResult<NewsPage> {
    member(pool, account, game_id).await?;
    let limit = page_limit(limit)?;
    let mut conn = pool.acquire().await?;
    if let Some(id) = cursor {
        let found: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM news_item WHERE id = $1 AND game_id = $2)",
        )
        .bind(id)
        .bind(game_id)
        .fetch_one(&mut *conn)
        .await?;
        if !found {
            return Err(super::bad_cursor());
        }
    }
    let mut news = before(&mut conn, game_id, cursor, limit + 1).await?;
    let more = news.len() as i64 > limit;
    if more {
        news.remove(0);
    }
    let next_before = more.then(|| news[0].id);
    Ok(NewsPage { news, next_before })
}

/// POST /games/:id/news/clear: hides everything up to `through_id` in your Recent news (per
/// player, never goes backwards). A `player` event tells your other tabs.
pub async fn clear(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    through_id: i64,
    now: DateTime<Utc>,
) -> ApiResult<Cleared> {
    let mut act = begin(pool, account, game_id, now).await?;
    let me = act.me.id;
    let through: i64 = sqlx::query_scalar(
        "UPDATE game_player SET news_cleared_through = GREATEST(COALESCE(news_cleared_through, 0), $2) \
         WHERE id = $1 RETURNING news_cleared_through",
    )
    .bind(me)
    .bind(through_id)
    .fetch_one(&mut *act.tx)
    .await?;
    emit_to(
        &mut act.tx,
        game_id,
        "player",
        json!({ "player_ids": [me], "news_cleared_through": through }),
        Some(&[me]),
    )
    .await?;
    act.tx.commit().await?;
    Ok(Cleared {
        news_cleared_through: through,
    })
}
