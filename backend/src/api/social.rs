//! REST for the social features (tasks/contracts/social.md). Handlers only: each calls the
//! service function in `crate::social` that its MCP tool calls too.

use axum::{
    Json,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::StatusCode,
};
use chrono::Utc;
use serde::Deserialize;
use uuid::Uuid;

use super::AppState;
use crate::auth::CurrentAccount;
use crate::error::{ApiError, ApiResult};
use crate::social::MessageKind;
use crate::social::crews::{self, CrewReply, InviteReply};
use crate::social::dms::{self, DmMessages, Sent, ThreadReply, Threads};
use crate::social::news::{self, Cleared, NewsPage};
use crate::social::sitdowns::{self, Said, SitdownMessages, SitdownReply};
use crate::social::status::{self, StatusReply, StatusRequest};

type Created<T> = ApiResult<(StatusCode, Json<T>)>;

fn query<T>(q: Result<Query<T>, QueryRejection>) -> ApiResult<T> {
    q.map(|Query(q)| q)
        .map_err(|e| ApiError::bad_request(e.body_text()))
}

#[derive(Debug, Deserialize)]
pub struct NewMessage {
    #[serde(default)]
    pub kind: MessageKind,
    pub body: String,
}

#[derive(Debug, Deserialize)]
pub struct Pitch {
    pub pitch: String,
}

#[derive(Debug, Deserialize)]
pub struct NewSitdown {
    pub player_ids: Vec<Uuid>,
    #[serde(default)]
    pub crew_only: bool,
}

#[derive(Debug, Deserialize)]
pub struct CrewName {
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct PlayerRef {
    pub player_id: Uuid,
}

#[derive(Debug, Deserialize)]
pub struct ClearNews {
    pub through_id: i64,
}

#[derive(Debug, Deserialize)]
pub struct MessagePage {
    pub before: Option<Uuid>,
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct NewsCursor {
    pub before: Option<i64>,
    pub limit: Option<i64>,
}

// ---- DMs ----

/// GET /games/{id}/dms
pub async fn list_dms(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
) -> ApiResult<Json<Threads>> {
    let Path(id) = path?;
    Ok(Json(dms::list(&state.pool, &current.account, id).await?))
}

/// POST /games/{id}/dms/{player_id}/request
pub async fn request_dm(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<Pitch>, JsonRejection>,
) -> Created<ThreadReply> {
    let Path((id, player_id)) = path?;
    let Json(b) = body?;
    let reply = dms::request(
        &state.pool,
        &current.account,
        id,
        player_id,
        &b.pitch,
        Utc::now(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(reply)))
}

/// POST /games/{id}/dms/{player_id}/accept
pub async fn accept_dm(
    state: State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> ApiResult<Json<ThreadReply>> {
    answer_dm(state, current, path, true).await
}

/// POST /games/{id}/dms/{player_id}/decline
pub async fn decline_dm(
    state: State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> ApiResult<Json<ThreadReply>> {
    answer_dm(state, current, path, false).await
}

async fn answer_dm(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    accept: bool,
) -> ApiResult<Json<ThreadReply>> {
    let Path((id, player_id)) = path?;
    Ok(Json(
        dms::answer(
            &state.pool,
            &current.account,
            id,
            player_id,
            accept,
            Utc::now(),
        )
        .await?,
    ))
}

/// POST /games/{id}/dms/{player_id}/messages
pub async fn send_dm(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<NewMessage>, JsonRejection>,
) -> Created<Sent> {
    let Path((id, player_id)) = path?;
    let Json(b) = body?;
    let sent = dms::send(
        &state.pool,
        &current.account,
        id,
        player_id,
        b.kind,
        &b.body,
        Utc::now(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(sent)))
}

/// GET /games/{id}/dms/{player_id}/messages?before=&limit=
pub async fn dm_messages(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    page: Result<Query<MessagePage>, QueryRejection>,
) -> ApiResult<Json<DmMessages>> {
    let Path((id, player_id)) = path?;
    let page = query(page)?;
    Ok(Json(
        dms::messages(
            &state.pool,
            &current.account,
            id,
            player_id,
            page.before,
            page.limit,
        )
        .await?,
    ))
}

// ---- sitdowns ----

/// POST /games/{id}/sitdowns
pub async fn call_sitdown(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<NewSitdown>, JsonRejection>,
) -> Created<SitdownReply> {
    let Path(id) = path?;
    let Json(b) = body?;
    let reply = sitdowns::call(
        &state.pool,
        &current.account,
        id,
        &b.player_ids,
        b.crew_only,
        Utc::now(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(reply)))
}

/// POST /games/{id}/sitdowns/{sitdown_id}/accept
pub async fn accept_sitdown(
    state: State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> ApiResult<Json<SitdownReply>> {
    answer_sitdown(state, current, path, true).await
}

/// POST /games/{id}/sitdowns/{sitdown_id}/decline
pub async fn decline_sitdown(
    state: State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> ApiResult<Json<SitdownReply>> {
    answer_sitdown(state, current, path, false).await
}

async fn answer_sitdown(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    accept: bool,
) -> ApiResult<Json<SitdownReply>> {
    let Path((id, sitdown_id)) = path?;
    Ok(Json(
        sitdowns::answer(
            &state.pool,
            &current.account,
            id,
            sitdown_id,
            accept,
            Utc::now(),
        )
        .await?,
    ))
}

/// POST /games/{id}/sitdowns/{sitdown_id}/leave
pub async fn leave_sitdown(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> ApiResult<Json<Said>> {
    let Path((id, sitdown_id)) = path?;
    Ok(Json(
        sitdowns::leave(&state.pool, &current.account, id, sitdown_id, Utc::now()).await?,
    ))
}

/// POST /games/{id}/sitdowns/{sitdown_id}/salute
pub async fn salute(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> ApiResult<Json<Said>> {
    let Path((id, sitdown_id)) = path?;
    Ok(Json(
        sitdowns::salute(&state.pool, &current.account, id, sitdown_id, Utc::now()).await?,
    ))
}

/// POST /games/{id}/sitdowns/{sitdown_id}/messages
pub async fn send_sitdown_message(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    body: Result<Json<NewMessage>, JsonRejection>,
) -> Created<Sent> {
    let Path((id, sitdown_id)) = path?;
    let Json(b) = body?;
    let sent = sitdowns::send(
        &state.pool,
        &current.account,
        id,
        sitdown_id,
        b.kind,
        &b.body,
        Utc::now(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(sent)))
}

/// GET /games/{id}/sitdowns/{sitdown_id}/messages?before=&limit=
pub async fn sitdown_messages(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
    page: Result<Query<MessagePage>, QueryRejection>,
) -> ApiResult<Json<SitdownMessages>> {
    let Path((id, sitdown_id)) = path?;
    let page = query(page)?;
    Ok(Json(
        sitdowns::messages(
            &state.pool,
            &current.account,
            id,
            sitdown_id,
            page.before,
            page.limit,
        )
        .await?,
    ))
}

// ---- crews ----

/// POST /games/{id}/crews
pub async fn create_crew(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<CrewName>, JsonRejection>,
) -> Created<CrewReply> {
    let Path(id) = path?;
    let Json(b) = body?;
    let reply = crews::create(&state.pool, &current.account, id, &b.name, Utc::now()).await?;
    Ok((StatusCode::CREATED, Json(reply)))
}

/// POST /games/{id}/crews/invites
pub async fn invite_to_crew(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<PlayerRef>, JsonRejection>,
) -> Created<InviteReply> {
    let Path(id) = path?;
    let Json(b) = body?;
    let reply =
        crews::invite_player(&state.pool, &current.account, id, b.player_id, Utc::now()).await?;
    Ok((StatusCode::CREATED, Json(reply)))
}

/// POST /games/{id}/crews/invites/{invite_id}/accept
pub async fn accept_crew_invite(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> ApiResult<Json<CrewReply>> {
    let Path((id, invite_id)) = path?;
    Ok(Json(
        crews::accept(&state.pool, &current.account, id, invite_id, Utc::now()).await?,
    ))
}

/// POST /games/{id}/crews/invites/{invite_id}/decline
pub async fn decline_crew_invite(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<(Uuid, Uuid)>, PathRejection>,
) -> ApiResult<Json<Said>> {
    let Path((id, invite_id)) = path?;
    Ok(Json(
        crews::decline(&state.pool, &current.account, id, invite_id, Utc::now()).await?,
    ))
}

/// POST /games/{id}/crews/leave
pub async fn leave_crew(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
) -> ApiResult<Json<Said>> {
    let Path(id) = path?;
    Ok(Json(
        crews::leave(&state.pool, &current.account, id, Utc::now()).await?,
    ))
}

/// POST /games/{id}/crews/kick
pub async fn kick_from_crew(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<PlayerRef>, JsonRejection>,
) -> ApiResult<Json<Said>> {
    let Path(id) = path?;
    let Json(b) = body?;
    Ok(Json(
        crews::kick(&state.pool, &current.account, id, b.player_id, Utc::now()).await?,
    ))
}

// ---- news and status ----

/// GET /games/{id}/news?before=&limit=
pub async fn news(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
    page: Result<Query<NewsCursor>, QueryRejection>,
) -> ApiResult<Json<NewsPage>> {
    let Path(id) = path?;
    let page = query(page)?;
    Ok(Json(
        news::page(&state.pool, &current.account, id, page.before, page.limit).await?,
    ))
}

/// POST /games/{id}/news/clear
pub async fn clear_news(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<ClearNews>, JsonRejection>,
) -> ApiResult<Json<Cleared>> {
    let Path(id) = path?;
    let Json(b) = body?;
    Ok(Json(
        news::clear(&state.pool, &current.account, id, b.through_id, Utc::now()).await?,
    ))
}

/// POST /games/{id}/status
pub async fn status_card(
    State(state): State<AppState>,
    current: CurrentAccount,
    path: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<StatusRequest>, JsonRejection>,
) -> ApiResult<Json<StatusReply>> {
    let Path(id) = path?;
    let Json(req) = body?;
    Ok(Json(
        status::card(
            &state.pool,
            state.parcels.as_ref(),
            &current.account,
            id,
            req,
            Utc::now(),
        )
        .await?,
    ))
}
