//! Crews (contract §4, rules.ts createCrew / inviteToCrew / acceptCrewInvite / leaveCrew /
//! kickFromCrew). One crew per player; only the Capo invites and kicks; accepting as another
//! crew's Capo merges that crew in and the inviter stays Capo; the Capo leaving dissolves it.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::sitdowns::Said;
use super::{Act, begin, emit_to};
use crate::entities::account::Account;
use crate::error::{ApiError, ApiResult};
use crate::game::{no_such_player, post_news};

pub const MAX_CREW_NAME: usize = 24;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Crew {
    pub id: Uuid,
    pub name: String,
    pub capo_player_id: Uuid,
    pub member_ids: Vec<Uuid>, // the capo included, by name
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct CrewInvite {
    pub id: Uuid,
    pub crew_id: Uuid,
    pub crew_name: String,
    pub from_player_id: Uuid,
    pub to_player_id: Uuid,
    pub merge: bool, // the invitee is another crew's Capo: accepting merges that crew in
    pub at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct CrewReply {
    pub message: String,
    pub crew: Crew,
}

#[derive(Debug, Serialize)]
pub struct InviteReply {
    pub message: String,
    pub invite: CrewInvite,
}

macro_rules! crew_select {
    () => {
        "SELECT c.id, c.name, c.capo_player_id, \
     COALESCE(array_agg(gp.id ORDER BY COALESCE(pr.display_name, a.username)) FILTER (WHERE gp.id IS NOT NULL), \
     '{}') AS member_ids \
     FROM crew c LEFT JOIN game_player gp ON gp.crew_id = c.id \
     LEFT JOIN account a ON a.id = gp.account_id LEFT JOIN profile pr ON pr.id = gp.character "
    };
}

macro_rules! invite_select {
    () => {
        "SELECT ci.id, ci.crew_id, c.name AS crew_name, ci.from_player_id, ci.to_player_id, \
     EXISTS (SELECT 1 FROM crew t WHERE t.capo_player_id = ci.to_player_id AND t.id <> ci.crew_id) AS merge, ci.at \
     FROM crew_invite ci JOIN crew c ON c.id = ci.crew_id "
    };
}

/// Every crew in the game, by name.
pub async fn all(conn: &mut PgConnection, game_id: Uuid) -> ApiResult<Vec<Crew>> {
    let sql = concat!(
        crew_select!(),
        " WHERE c.game_id = $1 GROUP BY c.id ORDER BY lower(c.name)"
    );
    Ok(sqlx::query_as(sql).bind(game_id).fetch_all(conn).await?)
}

async fn one(conn: &mut PgConnection, crew_id: Uuid) -> ApiResult<Option<Crew>> {
    let sql = concat!(crew_select!(), " WHERE c.id = $1 GROUP BY c.id");
    Ok(sqlx::query_as(sql)
        .bind(crew_id)
        .fetch_optional(conn)
        .await?)
}

/// Pending invites to `me` (the snapshot's `my_invites.crews`).
pub async fn invites_to(conn: &mut PgConnection, me: Uuid) -> ApiResult<Vec<CrewInvite>> {
    let sql = concat!(
        invite_select!(),
        " WHERE ci.to_player_id = $1 AND ci.status = 'pending' ORDER BY ci.at"
    );
    Ok(sqlx::query_as(sql).bind(me).fetch_all(conn).await?)
}

async fn invite(conn: &mut PgConnection, invite_id: Uuid) -> ApiResult<CrewInvite> {
    let sql = concat!(invite_select!(), " WHERE ci.id = $1");
    Ok(sqlx::query_as(sql).bind(invite_id).fetch_one(conn).await?)
}

/// "the Lupertazzi crew", but just "The Bada Bing" when the name already starts with "The"
/// (rules.ts theCrew).
pub fn the_crew(name: &str) -> String {
    // names are normalized: single spaces
    let starts_with_the = name
        .get(..4)
        .is_some_and(|w| w.eq_ignore_ascii_case("the "));
    if starts_with_the {
        name.to_string()
    } else {
        format!("the {name} crew")
    }
}

/// The caller's crew, if any.
async fn my_crew(act: &mut Act) -> ApiResult<Option<Crew>> {
    match act.me.crew_id {
        Some(id) => one(&mut act.tx, id).await,
        None => Ok(None),
    }
}

/// The `crew` event (everyone): who, what, and each crew that changed or went away.
async fn emit_crew(
    act: &mut Act,
    game_id: Uuid,
    action: &str,
    player_id: Uuid,
    changed: &[Uuid],
    removed: &[Uuid],
) -> ApiResult<()> {
    let mut crews = Vec::new();
    for id in changed {
        if let Some(crew) = one(&mut act.tx, *id).await? {
            crews.push(crew);
        }
    }
    let by = act.me.id;
    emit_to(
        &mut act.tx,
        game_id,
        "crew",
        json!({ "action": action, "player_id": player_id, "by_player_id": by, "crews": crews,
                "removed_crew_ids": removed }),
        None,
    )
    .await
}

async fn emit_invite(
    act: &mut Act,
    game_id: Uuid,
    action: &str,
    invite: &CrewInvite,
) -> ApiResult<()> {
    emit_to(
        &mut act.tx,
        game_id,
        "crew_invite",
        json!({ "action": action, "invite": invite }),
        Some(&[invite.from_player_id, invite.to_player_id]),
    )
    .await
}

async fn set_crew(conn: &mut PgConnection, player: Uuid, crew: Option<Uuid>) -> ApiResult<()> {
    sqlx::query("UPDATE game_player SET crew_id = $2 WHERE id = $1")
        .bind(player)
        .bind(crew)
        .execute(conn)
        .await?;
    Ok(())
}

/// POST /games/:id/crews
pub async fn create(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    name: &str,
    now: DateTime<Utc>,
) -> ApiResult<CrewReply> {
    let mut act = begin(pool, account, game_id, now).await?;
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(ApiError::bad_request("Give your crew a name."));
    }
    if name.chars().count() > MAX_CREW_NAME {
        return Err(ApiError::bad_request(format!(
            "Crew names are at most {MAX_CREW_NAME} characters."
        )));
    }
    if let Some(existing) = my_crew(&mut act).await? {
        return Err(ApiError::conflict(format!(
            "You're already in {}.",
            the_crew(&existing.name)
        )));
    }
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM crew WHERE game_id = $1 AND lower(name) = lower($2))",
    )
    .bind(game_id)
    .bind(&name)
    .fetch_one(&mut *act.tx)
    .await?;
    if taken {
        return Err(ApiError::conflict(format!(
            "There's already a crew called {name}."
        )));
    }
    let me = act.me.clone();
    let crew_id: Uuid = sqlx::query_scalar(
        "INSERT INTO crew (game_id, capo_player_id, name) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(game_id)
    .bind(me.id)
    .bind(&name)
    .fetch_one(&mut *act.tx)
    .await?;
    set_crew(&mut act.tx, me.id, Some(crew_id)).await?;
    let text = format!("{} founded {}.", me.name, the_crew(&name));
    post_news(&mut act.tx, game_id, "crew", &text, Some(me.id), None).await?;
    emit_crew(&mut act, game_id, "founded", me.id, &[crew_id], &[]).await?;
    let crew = one(&mut act.tx, crew_id).await?.expect("just created");
    act.tx.commit().await?;
    Ok(CrewReply {
        message: format!("You founded {name}. You're its Capo."),
        crew,
    })
}

/// POST /games/:id/crews/invites (Capo only).
pub async fn invite_player(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    player_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<InviteReply> {
    let mut act = begin(pool, account, game_id, now).await?;
    let Some(crew) = my_crew(&mut act).await? else {
        return Err(ApiError::conflict("Create a crew first."));
    };
    let me = act.me.id;
    if crew.capo_player_id != me {
        return Err(ApiError::conflict(
            "Only your crew's Capo can invite players.",
        ));
    }
    let target = match act.roster.get(player_id) {
        Some(p) if p.id != me => p.clone(),
        Some(_) => return Err(ApiError::conflict("Pick another player to invite.")),
        None => return Err(ApiError::conflict(no_such_player(player_id))),
    };
    if target.crew_id == Some(crew.id) {
        return Err(ApiError::conflict(format!(
            "{} is already in {}.",
            target.name, crew.name
        )));
    }
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM crew_invite WHERE crew_id = $1 AND to_player_id = $2 AND status = 'pending')",
    )
    .bind(crew.id)
    .bind(target.id)
    .fetch_one(&mut *act.tx)
    .await?;
    if pending {
        return Err(ApiError::conflict(format!(
            "{} already has an invite.",
            target.name
        )));
    }
    if target.out_reason.is_some() {
        return Err(ApiError::conflict(format!(
            "{} is out of the game.",
            target.name
        )));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO crew_invite (crew_id, from_player_id, to_player_id, at) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(crew.id)
    .bind(me)
    .bind(target.id)
    .bind(now)
    .fetch_one(&mut *act.tx)
    .await?;
    let invite = invite(&mut act.tx, id).await?;
    let mut message = format!("Invite sent to {}.", target.name);
    if invite.merge
        && let Some(theirs) = target.crew_id
        && let Some(theirs) = one(&mut act.tx, theirs).await?
    {
        message += &format!(
            " If they accept, {} merges into {}.",
            theirs.name, crew.name
        );
    }
    emit_invite(&mut act, game_id, "sent", &invite).await?;
    act.tx.commit().await?;
    Ok(InviteReply { message, invite })
}

/// The pending invite `invite_id` to the caller, in this game.
async fn my_pending_invite(act: &mut Act, game_id: Uuid, invite_id: Uuid) -> ApiResult<CrewInvite> {
    let sql = concat!(
        invite_select!(),
        " WHERE ci.id = $1 AND ci.to_player_id = $2 AND ci.status = 'pending' AND c.game_id = $3"
    );
    let found: Option<CrewInvite> = sqlx::query_as(sql)
        .bind(invite_id)
        .bind(act.me.id)
        .bind(game_id)
        .fetch_optional(&mut *act.tx)
        .await?;
    match found {
        Some(invite) if act.me.crew_id != Some(invite.crew_id) => Ok(invite),
        _ => Err(ApiError::conflict("That invite is gone.")),
    }
}

async fn mark(conn: &mut PgConnection, invite_id: Uuid, status: &str) -> ApiResult<()> {
    sqlx::query("UPDATE crew_invite SET status = $2 WHERE id = $1")
        .bind(invite_id)
        .bind(status)
        .execute(conn)
        .await?;
    Ok(())
}

/// POST /games/:id/crews/invites/:invite_id/accept
pub async fn accept(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    invite_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<CrewReply> {
    let mut act = begin(pool, account, game_id, now).await?;
    let invite = my_pending_invite(&mut act, game_id, invite_id).await?;
    let me = act.me.clone();
    let crew = one(&mut act.tx, invite.crew_id)
        .await?
        .expect("joined above");
    let theirs = my_crew(&mut act).await?;
    mark(&mut act.tx, invite.id, "accepted").await?;

    let (action, message, text, changed, removed) = match theirs {
        // Another crew's Capo brings their whole crew: merged in, theirs dissolved, the inviter stays Capo.
        Some(theirs) if theirs.capo_player_id == me.id => {
            sqlx::query("UPDATE game_player SET crew_id = $2 WHERE crew_id = $1")
                .bind(theirs.id)
                .bind(crew.id)
                .execute(&mut *act.tx)
                .await?;
            sqlx::query("DELETE FROM crew WHERE id = $1")
                .bind(theirs.id)
                .execute(&mut *act.tx)
                .await?;
            (
                "merged",
                format!("You merged {} into {}.", theirs.name, crew.name),
                format!(
                    "{} merged {} into {}.",
                    me.name,
                    the_crew(&theirs.name),
                    crew.name
                ),
                vec![crew.id],
                vec![theirs.id],
            )
        }
        // A member of another crew leaves it first.
        theirs => {
            set_crew(&mut act.tx, me.id, Some(crew.id)).await?;
            let mut changed = vec![crew.id];
            changed.extend(theirs.map(|t| t.id));
            (
                "joined",
                format!("You joined {}.", crew.name),
                format!("{} joined {}.", me.name, the_crew(&crew.name)),
                changed,
                vec![],
            )
        }
    };
    // Invites from this crew to players who are now in it are withdrawn.
    sqlx::query(
        "DELETE FROM crew_invite WHERE crew_id = $1 AND status = 'pending' \
         AND to_player_id IN (SELECT id FROM game_player WHERE crew_id = $1)",
    )
    .bind(crew.id)
    .execute(&mut *act.tx)
    .await?;
    emit_invite(&mut act, game_id, "accepted", &invite).await?;
    post_news(&mut act.tx, game_id, "crew", &text, Some(me.id), None).await?;
    emit_crew(&mut act, game_id, action, me.id, &changed, &removed).await?;
    let crew = one(&mut act.tx, crew.id).await?.expect("still there");
    act.tx.commit().await?;
    Ok(CrewReply { message, crew })
}

/// POST /games/:id/crews/invites/:invite_id/decline
pub async fn decline(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    invite_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<Said> {
    let mut act = begin(pool, account, game_id, now).await?;
    let invite = my_pending_invite(&mut act, game_id, invite_id).await?;
    mark(&mut act.tx, invite.id, "declined").await?;
    emit_invite(&mut act, game_id, "declined", &invite).await?;
    act.tx.commit().await?;
    Ok(Said {
        message: format!("You turned down {}.", invite.crew_name),
    })
}

/// POST /games/:id/crews/leave: a member leaves; the Capo leaving dissolves the crew.
pub async fn leave(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<Said> {
    let mut act = begin(pool, account, game_id, now).await?;
    let Some(crew) = my_crew(&mut act).await? else {
        return Err(ApiError::conflict("You're not in a crew."));
    };
    let me = act.me.clone();
    let message = if crew.capo_player_id == me.id {
        // Members go crewless (FK ON DELETE SET NULL); its invites go with it.
        sqlx::query("DELETE FROM crew WHERE id = $1")
            .bind(crew.id)
            .execute(&mut *act.tx)
            .await?;
        let text = format!("{} dissolved {}.", me.name, the_crew(&crew.name));
        post_news(&mut act.tx, game_id, "crew", &text, Some(me.id), None).await?;
        emit_crew(&mut act, game_id, "dissolved", me.id, &[], &[crew.id]).await?;
        format!("You dissolved {}.", crew.name)
    } else {
        set_crew(&mut act.tx, me.id, None).await?;
        let text = format!("{} left {}.", me.name, the_crew(&crew.name));
        post_news(&mut act.tx, game_id, "crew", &text, Some(me.id), None).await?;
        emit_crew(&mut act, game_id, "left", me.id, &[crew.id], &[]).await?;
        format!("You left {}.", crew.name)
    };
    act.tx.commit().await?;
    Ok(Said { message })
}

/// POST /games/:id/crews/kick (Capo only).
pub async fn kick(
    pool: &PgPool,
    account: &Account,
    game_id: Uuid,
    player_id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<Said> {
    let mut act = begin(pool, account, game_id, now).await?;
    let me = act.me.clone();
    let crew = match my_crew(&mut act).await? {
        Some(crew) if crew.capo_player_id == me.id => crew,
        _ => {
            return Err(ApiError::conflict(
                "Only your crew's Capo can kick players.",
            ));
        }
    };
    let target = match act.roster.get(player_id) {
        Some(p) if p.id != me.id && p.crew_id == Some(crew.id) => p.clone(),
        Some(_) => return Err(ApiError::conflict("They're not in your crew.")),
        None => return Err(ApiError::conflict(no_such_player(player_id))),
    };
    set_crew(&mut act.tx, target.id, None).await?;
    let text = format!(
        "{} kicked {} out of {}.",
        me.name,
        target.name,
        the_crew(&crew.name)
    );
    post_news(&mut act.tx, game_id, "crew", &text, Some(me.id), None).await?;
    emit_crew(&mut act, game_id, "kicked", target.id, &[crew.id], &[]).await?;
    act.tx.commit().await?;
    Ok(Said {
        message: format!("Kicked {} out of {}.", target.name, crew.name),
    })
}

#[cfg(test)]
mod tests {
    use super::the_crew;

    #[test]
    fn crew_names_read_like_the_webapp() {
        assert_eq!(the_crew("Lupertazzi"), "the Lupertazzi crew");
        assert_eq!(the_crew("The Bada Bing"), "The Bada Bing");
        assert_eq!(the_crew("the bing"), "the bing");
        assert_eq!(the_crew("Theodore"), "the Theodore crew");
    }
}
