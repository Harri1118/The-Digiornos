//! Status cards (`/status`, contract §6): built by the server from the game's state, with the
//! rows and formatting of commands.ts `statusCard`. Private by default (nothing stored, no
//! event); shared into a DM or a sitdown as a `card` chat message.

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Channel, ChatMessage, begin, insert_message, pace};
use crate::entities::account::Account;
use crate::entities::game::player::{JAILED, Player};
use crate::entities::game::property::{BURNT, ENHANCED, Property, property_columns};
use crate::error::{ApiError, ApiResult};
use crate::game::rules::{foreclosure_chance, usd};
use crate::parcel_api::ParcelApi;

#[derive(Debug, Clone, Serialize)]
pub struct Card {
    pub title: String,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub label: &'static str,
    pub value: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub alert: bool,
}

fn row(label: &'static str, value: impl Into<String>, alert: bool) -> Row {
    Row {
        label,
        value: value.into(),
        alert,
    }
}

/// Where to share a card: a DM (an accepted thread) or a sitdown you've joined.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
pub struct Share {
    /// The other player of a DM thread.
    pub player_id: Option<Uuid>,
    /// A sitdown you've joined.
    pub sitdown_id: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
pub struct StatusRequest {
    /// A player's card (players[].id) ...
    pub player_id: Option<Uuid>,
    /// ... or a property's (its BBL).
    pub bbl: Option<i64>,
    /// Share it into a chat; omit to keep it private.
    pub share: Option<Share>,
}

#[derive(Debug, Serialize)]
pub struct StatusReply {
    pub card: Card,
    pub message: Option<ChatMessage>,
}

fn role(role: &str) -> &str {
    match role {
        "capo" => "Capo",
        "consigliere" => "Consigliere",
        _ => "Made Man",
    }
}

fn player_status(status: &str) -> &str {
    match status {
        "disconnected" => "Disconnected",
        "won" => "Won",
        "defeated" => "Defeated",
        _ => "Active",
    }
}

fn player_card(p: &Player, owned: &[Property]) -> Card {
    let jailed = p.status == JAILED;
    let worth: i64 = owned.iter().map(|o| o.worth).sum();
    Card {
        title: p.name.clone(),
        rows: vec![
            row("Role", role(&p.role), false),
            if jailed {
                row("Status", "Jailed!", true)
            } else {
                row("Status", player_status(&p.status), false)
            },
            row("Balance", usd(p.balance), false),
            row("Properties", owned.len().to_string(), false),
            row("Portfolio worth", usd(worth), false),
            row(
                "Foreclosures",
                p.foreclosures.to_string(),
                p.foreclosures > 0,
            ),
        ],
    }
}

fn property_card(p: &Property, address: &str, owner: Option<&str>) -> Card {
    let owner = if p.foreclosed {
        "Bank (foreclosed)"
    } else {
        owner.unwrap_or("On the market")
    };
    let risk = foreclosure_chance(p);
    let at_risk = risk > 0.0 && !p.foreclosed;
    let burns = if at_risk {
        format!("{} · {}% foreclosure risk", p.burns, (risk * 100.0).round())
    } else {
        p.burns.to_string()
    };
    let vested = if p.vested > 0 {
        format!("{} · {:.1}% APY", usd(p.vested), p.apy * 100.0)
    } else {
        "None".to_string()
    };
    Card {
        title: address.to_string(),
        rows: vec![
            row("Owner", owner, false),
            row("Worth", usd(p.worth), false),
            match p.health.as_str() {
                BURNT => row("Health", "Burnt", true),
                ENHANCED => row("Health", "Enhanced", false),
                _ => row("Health", "Intact", false),
            },
            row("Times burnt", burns, at_risk),
            row("Vested", vested, false),
        ],
    }
}

/// POST /games/:id/status
pub async fn card(
    pool: &sqlx::PgPool,
    parcels: &dyn ParcelApi,
    account: &Account,
    game_id: Uuid,
    req: StatusRequest,
    now: DateTime<Utc>,
) -> ApiResult<StatusReply> {
    let target = match (req.player_id, req.bbl) {
        (Some(id), None) => Ok(id),
        (None, Some(bbl)) => Err(bbl),
        _ => return Err(ApiError::bad_request("Pick a player or a property.")),
    };
    let share = match req.share {
        None => None,
        Some(Share {
            player_id: Some(id),
            sitdown_id: None,
        }) => Some(Ok(id)),
        Some(Share {
            player_id: None,
            sitdown_id: Some(id),
        }) => Some(Err(id)),
        Some(_) => {
            return Err(ApiError::bad_request(
                "Share with one chat: a player_id or a sitdown_id.",
            ));
        }
    };
    // The address comes from the parcel API: look it up before taking any locks.
    let address = match target {
        Err(bbl) => Some(match parcels.lookup(&[bbl]).await {
            Ok(found) => found.into_iter().next().map(|p| p.Address),
            Err(err) => {
                tracing::warn!(bbl, error = %err, "parcel lookup failed; the card goes without the address");
                None
            }
        }),
        Ok(_) => None,
    };
    let mut act = begin(pool, account, game_id, now).await?;
    let card = match target {
        Ok(player_id) => {
            let player = act
                .roster
                .get(player_id)
                .cloned()
                .ok_or_else(|| ApiError::not_found("No such player."))?;
            let sql = concat!(
                "SELECT ",
                property_columns!(),
                " FROM game_property WHERE game_id = $1 AND owner_player_id = $2 AND NOT foreclosed"
            );
            let owned: Vec<Property> = sqlx::query_as(sql)
                .bind(game_id)
                .bind(player.id)
                .fetch_all(&mut *act.tx)
                .await?;
            player_card(&player, &owned)
        }
        Err(bbl) => {
            let sql = concat!(
                "SELECT ",
                property_columns!(),
                " FROM game_property WHERE game_id = $1 AND bbl = $2"
            );
            let p: Property = sqlx::query_as(sql)
                .bind(game_id)
                .bind(bbl)
                .fetch_optional(&mut *act.tx)
                .await?
                .ok_or_else(|| ApiError::not_found("That property doesn't exist."))?;
            let owner = p.owner_player_id.map(|id| act.roster.name(id));
            let title = address.flatten().unwrap_or_else(|| format!("BBL {bbl}"));
            property_card(&p, &title, owner)
        }
    };
    let Some(share) = share else {
        // Private: only you see it; nothing is stored.
        return Ok(StatusReply {
            card,
            message: None,
        });
    };
    let me = act.me.id;
    let body = Some(serde_json::to_value(&card).expect("a card serializes"));
    let message = match share {
        Ok(player_id) => {
            let (thread, them) = super::dms::open_thread(&mut act, game_id, player_id).await?;
            pace::take_turn(&mut act.tx, account, now).await?;
            let m = insert_message(
                &mut act.tx,
                game_id,
                me,
                Channel::Dm(thread.id),
                ("card", None, body),
                now,
            )
            .await?;
            super::dms::emit_chat(&mut act.tx, game_id, thread.id, [me, them], &m).await?;
            m
        }
        Err(sitdown_id) => {
            let sitdown = super::sitdowns::open_for_send(&mut act, game_id, sitdown_id).await?;
            pace::take_turn(&mut act.tx, account, now).await?;
            let m = insert_message(
                &mut act.tx,
                game_id,
                me,
                Channel::Sitdown(sitdown.id),
                ("card", None, body),
                now,
            )
            .await?;
            super::sitdowns::emit_chat(&mut act.tx, game_id, &sitdown, &m).await?;
            m
        }
    };
    act.tx.commit().await?;
    Ok(StatusReply {
        card,
        message: Some(message),
    })
}
