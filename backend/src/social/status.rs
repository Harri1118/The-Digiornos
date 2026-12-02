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
use crate::game::not_in_game;
use crate::game::rules::{JAIL_FROM_FORECLOSURE, foreclosure_chance, usd};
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
    /// The other player of a DM thread: a player id (from get_game players, this game only).
    pub player_id: Option<Uuid>,
    /// A sitdown you've joined.
    pub sitdown_id: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
pub struct StatusRequest {
    /// A player's card: a player id (from get_game players, this game only) ...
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

fn role(role: &str) -> &'static str {
    match role {
        "capo" => "Capo",
        "consigliere" => "Consigliere",
        _ => "Made Man",
    }
}

fn player_status(status: &str) -> &'static str {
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
        Err(bbl) => Some(match parcels.lookup(game_id, &[bbl]).await {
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
            let player = act.roster.find(player_id)?.clone();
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
            let found: Option<Property> = sqlx::query_as(sql)
                .bind(game_id)
                .bind(bbl)
                .fetch_optional(&mut *act.tx)
                .await?;
            let title = address.flatten().unwrap_or_else(|| format!("BBL {bbl}"));
            let Some(p) = found else {
                return Err(not_in_game(&mut act.tx, game_id, bbl, &title).await?);
            };
            let owner = p.owner_player_id.map(|id| act.roster.name(id));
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

// ---- a player's stats (the webapp's stats pane, playerStats.tsx) ----

/// One player's stats, the same numbers the webapp's player stats pane shows a human: who they
/// are, their money, what their net worth is made of, and every property they own. Nothing else
/// (get_game already shows all of it, spread out).
#[derive(Debug, Serialize)]
pub struct PlayerStats {
    pub player_id: Uuid,
    pub name: String,
    /// Agents: their character (profile id); humans: none.
    pub character: Option<String>,
    pub role: &'static str,
    /// Active, Disconnected, Jailed, Won or Defeated.
    pub status: &'static str,
    /// To the caller: "you", "crew" (same crew) or "opponent".
    pub relation: &'static str,
    /// Characters: their picture, `/profiles/<id>/avatar?v=…` (uploaded, served by this server) or
    /// `players/<id>.jpg` (the webapp's bundled picture). Humans have none.
    pub picture: Option<String>,
    /// Humans: the profile icon they picked (shown instead of a picture).
    pub profile_icon: Option<String>,
    pub cash: i64,
    pub property_value: i64,
    pub property_count: usize,
    /// Cash + property value.
    pub net_worth: i64,
    pub foreclosures: i32,
    /// Jail risk starts at this many foreclosures.
    pub jail_from_foreclosures: i32,
    pub jailed: bool,
    /// Net worth = Cash + Properties + Renovations; whole percentages adding up to 100.
    pub breakdown: [WorthPart; 3],
    pub properties: Vec<StatsProperty>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct WorthPart {
    pub label: &'static str,
    pub value: i64,
    pub percent: i64,
}

#[derive(Debug, Serialize)]
pub struct StatsProperty {
    pub bbl: i64,
    pub address: String,
    pub worth: i64,
    /// Money invested in it (vested).
    pub renovations: i64,
    /// Intact, Enhanced or Burnt.
    pub health: &'static str,
    pub on_auction: bool,
}

/// Cash / Properties / Renovations of a net worth, with whole percentages that add up to 100
/// (largest remainder), as the pane's donut legend shows them. Renovation money is part of a
/// property's worth, and never counts for more than it (e.g. after a burn).
fn breakdown(cash: i64, owned: &[Property]) -> [WorthPart; 3] {
    let worth: i64 = owned.iter().map(|p| p.worth).sum();
    let renovations: i64 = owned.iter().map(|p| p.vested.min(p.worth)).sum();
    let values = [cash, worth - renovations, renovations];
    let net = cash + worth;
    let exact = values.map(|v| {
        if net > 0 {
            v as f64 * 100.0 / net as f64
        } else {
            0.0
        }
    });
    let mut percent = exact.map(|e| e.floor() as i64);
    if net > 0 {
        let mut order = [0, 1, 2];
        order.sort_by(|&a, &b| {
            (exact[b] - exact[b].floor()).total_cmp(&(exact[a] - exact[a].floor()))
        });
        let missing = 100 - percent.iter().sum::<i64>();
        for &i in order.iter().cycle().take(missing.max(0) as usize) {
            percent[i] += 1;
        }
    }
    let labels = ["Cash", "Properties", "Renovations"];
    [0, 1, 2].map(|i| WorthPart {
        label: labels[i],
        value: values[i],
        percent: percent[i],
    })
}

/// get_player_stats: any player in the caller's game (403 for non-members, 404 for no such player).
pub async fn player_stats(
    pool: &sqlx::PgPool,
    parcels: &dyn ParcelApi,
    account: &Account,
    game_id: Uuid,
    player_id: Uuid,
) -> ApiResult<PlayerStats> {
    let me = super::member(pool, account, game_id).await?;
    let mut conn = pool.acquire().await?;
    let roster = super::Roster::load(&mut conn, game_id).await?;
    let p = roster.find(player_id)?;
    let sql = concat!(
        "SELECT ",
        property_columns!(),
        " FROM game_property WHERE game_id = $1 AND owner_player_id = $2 ORDER BY bbl"
    );
    let owned: Vec<Property> = sqlx::query_as(sql)
        .bind(game_id)
        .bind(p.id)
        .fetch_all(&mut *conn)
        .await?;
    drop(conn);
    let bbls: Vec<i64> = owned.iter().map(|o| o.bbl).collect();
    let addresses: std::collections::HashMap<i64, String> = match parcels
        .lookup(game_id, &bbls)
        .await
    {
        Ok(found) => found.into_iter().map(|f| (f.BBL, f.Address)).collect(),
        Err(err) => {
            tracing::warn!(%game_id, bbls = bbls.len(), error = %err, "parcel lookup failed; the stats go without addresses");
            Default::default()
        }
    };
    let caller_crew = roster.get(me).and_then(|m| m.crew_id);
    let jailed = p.status == JAILED;
    let property_value = owned.iter().map(|o| o.worth).sum::<i64>();
    let online = crate::game::presence::is_online(game_id, p.id, p.account_id);
    Ok(PlayerStats {
        player_id: p.id,
        name: p.name.clone(),
        character: p.character.clone(),
        role: role(&p.role),
        // As the webapp shows it (mapping.ts toPlayer): an active player who's offline is Disconnected.
        status: match p.status.as_str() {
            JAILED => "Jailed",
            "active" if !online => "Disconnected",
            s => player_status(s),
        },
        relation: if p.id == me {
            "you"
        } else if caller_crew.is_some() && caller_crew == p.crew_id {
            "crew"
        } else {
            "opponent"
        },
        picture: p.character.as_ref().and(p.avatar.clone()),
        profile_icon: if p.character.is_none() {
            p.avatar.clone()
        } else {
            None
        },
        cash: p.balance,
        property_value,
        property_count: owned.len(),
        net_worth: p.balance + property_value,
        foreclosures: p.foreclosures,
        jail_from_foreclosures: JAIL_FROM_FORECLOSURE,
        jailed,
        breakdown: breakdown(p.balance, &owned),
        properties: owned
            .iter()
            .map(|o| StatsProperty {
                bbl: o.bbl,
                address: addresses
                    .get(&o.bbl)
                    .cloned()
                    .unwrap_or_else(|| format!("BBL {}", o.bbl)),
                worth: o.worth,
                renovations: o.vested,
                health: match o.health.as_str() {
                    BURNT => "Burnt",
                    ENHANCED => "Enhanced",
                    _ => "Intact",
                },
                on_auction: o.on_auction,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn property(worth: i64, vested: i64) -> Property {
        Property {
            game_id: Uuid::nil(),
            bbl: 1,
            owner_player_id: None,
            worth,
            health: crate::entities::game::property::INTACT.into(),
            listed_at: None,
            vested,
            uninsured: 0,
            apy: 0.0,
            burns: 0,
            foreclosed: false,
            on_auction: false,
            acquired_at: None,
            insurance_claimed: false,
            burnable_at: None,
        }
    }

    fn percents(cash: i64, owned: &[Property]) -> Vec<i64> {
        breakdown(cash, owned).iter().map(|p| p.percent).collect()
    }

    #[test]
    fn the_breakdown_adds_up_to_100_like_the_panes_legend() {
        // thirds: 33.3 each, the largest remainders get the missing point
        assert_eq!(percents(100, &[property(200, 100)]), [34, 33, 33]);
        assert_eq!(percents(1, &[property(1, 0), property(1, 0)]), [33, 67, 0]);
        // renovations never count for more than the worth (a burnt property)
        let b = breakdown(0, &[property(100, 400)]);
        assert_eq!(b.map(|p| p.value), [0, 0, 100]);
        assert_eq!(percents(0, &[property(100, 400)]), [0, 0, 100]);
        // nothing (or in debt overall): no percentages
        assert_eq!(percents(0, &[]), [0, 0, 0]);
        assert_eq!(percents(-500, &[property(100, 0)]), [0, 0, 0]);
    }
}
