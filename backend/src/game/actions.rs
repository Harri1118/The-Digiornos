//! The property actions (buy, sell, burn, invest, transfer): one transaction each, with row locks.

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{
    address_of, emit, find_game, ledger, load_player, load_property, member_id, not_in_game,
    post_news,
};
use crate::entities::account::Account;
use crate::entities::game::player::{Player, player_columns, player_from};
use crate::entities::game::property::Property;
use crate::entities::game::{Game, game_columns};
use crate::error::{ApiError, ApiResult};
use crate::game::game_over;
use crate::game::rules::{self, Outcome};
use crate::parcel_api::ParcelApi;

/// After a buy or sell, that player (only) waits this long before the next one.
pub const TRADE_COOLDOWN: Duration = Duration::minutes(3);

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Buy,
    Sell,
    Burn,
    Invest,
    Transfer { to_player_id: Uuid },
}

#[derive(Debug, Serialize)]
pub struct ActionResult {
    pub message: String,
    pub player: Player,
    pub property: Property,
}

/// Runs one property action for the caller: locks the player and the property (so two players
/// can't buy the same one), applies the rule, and writes the result, the ledger, the news and the
/// realtime events in the same transaction.
pub async fn act(
    pool: &PgPool,
    parcels: &dyn ParcelApi,
    account: &Account,
    game_id: Uuid,
    bbl: i64,
    action: Action,
    now: DateTime<Utc>,
) -> ApiResult<ActionResult> {
    let game = find_game(pool, game_id).await?;
    let me_id = member_id(pool, game_id, account).await?;
    game_over::refuse_unless_running(&game, now)?;
    // The address is only for the messages; it's static, so look it up before taking any locks.
    let address = address_of(parcels, game_id, bbl).await;

    let mut tx = pool.begin().await?;
    // A share lock on the game: actions run side by side, but the game can't end mid-action
    // (ending takes it FOR UPDATE), and an action after the end sees it.
    let sql = concat!(
        "SELECT ",
        game_columns!(),
        " FROM game WHERE id = $1 FOR SHARE"
    );
    let game: Game = sqlx::query_as(sql)
        .bind(game_id)
        .fetch_one(&mut *tx)
        .await?;
    game_over::refuse_unless_running(&game, now)?;
    let me = load_player(&mut tx, me_id, true).await?;
    if me.out_reason.is_some() {
        return Err(ApiError::conflict("You're out of this game."));
    }
    let Some(property) = load_property(&mut tx, game_id, bbl, true).await? else {
        return Err(not_in_game(&mut tx, game_id, bbl, &address).await?);
    };

    let trades = matches!(action, Action::Buy | Action::Sell);
    if trades && let Some(until) = me.trade_cooldown_until.filter(|until| *until > now) {
        let secs = (until - now).num_milliseconds().div_euclid(1000) + 1;
        return Err(ApiError::new(
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            format!("Trade cooldown: you can buy or sell again in {secs} seconds."),
        ));
    }

    let mut outcome = match action {
        Action::Buy => rules::buy(&me, &property, &address),
        Action::Sell => rules::sell(&me, &property, &address),
        Action::Burn => rules::burn(
            &me,
            &property,
            &address,
            now,
            game.seconds_per_game_hour,
            &mut || rand::random::<f64>(),
        ),
        Action::Invest => rules::invest(&me, &property, &address),
        Action::Transfer { to_player_id } => {
            let sql = concat!(
                "SELECT ",
                player_columns!(),
                player_from!(),
                "WHERE gp.id = $1 AND gp.game_id = $2"
            );
            let to: Option<Player> = sqlx::query_as(sql)
                .bind(to_player_id)
                .bind(game_id)
                .fetch_optional(&mut *tx)
                .await?;
            if to.is_none() {
                return Err(ApiError::conflict(super::no_such_player(to_player_id)));
            }
            rules::transfer(&me, &property, &address, to.as_ref())
        }
    }
    .map_err(ApiError::conflict)?;
    // A new owner (buy, transfer) starts the insurance waiting period and has a claim of their own;
    // no owner (sold, foreclosed) clears both.
    if outcome.property.owner_player_id != property.owner_player_id {
        outcome.property.acquired_at = outcome.property.owner_player_id.map(|_| now);
        outcome.property.insurance_claimed = false;
    }

    let cooldown = trades.then(|| now + TRADE_COOLDOWN);
    write_outcome(&mut tx, &outcome, cooldown, now).await?;
    let player = load_player(&mut tx, me_id, false).await?;
    tx.commit().await?;
    let (name, to_player_id) = match action {
        Action::Buy => ("buy", None),
        Action::Sell => ("sell", None),
        Action::Burn => ("burn", None),
        Action::Invest => ("invest", None),
        Action::Transfer { to_player_id } => ("transfer", Some(to_player_id)),
    };
    tracing::info!(
        %game_id,
        player_id = %me_id,
        action = name,
        bbl,
        amount = outcome.cash.map_or(0, |(amount, _)| amount), // signed, the player's side
        to_player_id = to_player_id.map(tracing::field::display),
        "trade"
    );
    Ok(ActionResult {
        message: outcome.message,
        player,
        property: rules::with_burnable_at(outcome.property, game.seconds_per_game_hour),
    })
}

async fn write_outcome(
    tx: &mut PgConnection,
    o: &Outcome,
    cooldown: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> ApiResult<()> {
    let (p, me) = (&o.property, &o.player);
    sqlx::query(
        "UPDATE game_property SET owner_player_id = $3, worth = $4, health = $5, vested = $6, burns = $7, \
         foreclosed = $8, uninsured = $9, acquired_at = $10, insurance_claimed = $11 WHERE game_id = $1 AND bbl = $2",
    )
    .bind(p.game_id)
    .bind(p.bbl)
    .bind(p.owner_player_id)
    .bind(p.worth)
    .bind(&p.health)
    .bind(p.vested)
    .bind(p.burns)
    .bind(p.foreclosed)
    .bind(p.uninsured)
    .bind(p.acquired_at)
    .bind(p.insurance_claimed)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE game_player SET balance = $2, foreclosures = $3, status = $4, \
         trade_cooldown_until = COALESCE($5, trade_cooldown_until), \
         in_debt_since = CASE WHEN $2 < 0 THEN COALESCE(in_debt_since, $6) END WHERE id = $1",
    )
    .bind(me.id)
    .bind(me.balance)
    .bind(me.foreclosures)
    .bind(&me.status)
    .bind(cooldown)
    .bind(now) // in debt from now, unless already; out of debt clears it (the debt clock: game_over.rs)
    .execute(&mut *tx)
    .await?;
    if let Some((amount, reason)) = o.cash {
        ledger(tx, me.game_id, me.id, amount, reason, Some(p.bbl)).await?;
    }
    for news in &o.news {
        post_news(
            tx,
            me.game_id,
            news.kind,
            &news.text,
            Some(me.id),
            Some(p.bbl),
        )
        .await?;
    }
    emit(
        tx,
        p.game_id,
        "property",
        json!({ "bbl": p.bbl, "owner_player_id": p.owner_player_id }),
    )
    .await?;
    emit(
        tx,
        p.game_id,
        "player",
        json!({ "player_ids": rules::touched_players(o) }),
    )
    .await?;
    Ok(())
}
