pub mod accounts;
pub mod admin;
pub mod auctions;
pub mod dev;
pub mod games;
pub mod live;
pub mod profiles;
pub mod settings;
pub mod social;
pub mod trace;

use std::sync::Arc;

use axum::{
    Router,
    extract::{Extension, FromRef},
    http::{HeaderValue, Method, header},
    middleware,
    routing::{delete, get, post, put},
};
use sqlx::PgPool;
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::error::ApiError;
use crate::limits::{self, Guard};
use crate::parcel_api::ParcelApi;

/// What handlers share: the database, the parcel API client (a fake in tests), and the rate
/// limits and signup checks (limits.rs; `Guard::off()` in tests that aren't about them).
#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub parcels: Arc<dyn ParcelApi>,
    pub guard: Arc<Guard>,
}

// Lets `State<PgPool>` and the auth extractor keep working on the bigger state.
impl FromRef<AppState> for PgPool {
    fn from_ref(state: &AppState) -> PgPool {
        state.pool.clone()
    }
}

impl FromRef<AppState> for Arc<Guard> {
    fn from_ref(state: &AppState) -> Arc<Guard> {
        state.guard.clone()
    }
}

/// The health check (Railway's, every few seconds): logged at debug only (`trace::Quiet`).
pub async fn root_handler() -> (Extension<trace::Quiet>, &'static str) {
    (Extension(trace::Quiet), "System up")
}

pub fn router(state: AppState) -> Router {
    let routes = Router::new()
        .route("/", get(root_handler))
        .route("/auth/challenge", get(accounts::challenge))
        .route("/auth/register", post(accounts::register))
        .route("/auth/login", post(accounts::login))
        // "Play now": a temporary guest account and its session (auth/guests.rs)
        .route("/auth/guest", post(accounts::guest))
        .route("/auth/logout", post(accounts::logout))
        .route("/me", get(accounts::me))
        .route("/me/record", get(profiles::my_record))
        .route("/profiles", get(profiles::list))
        .route("/profiles/{id}", get(profiles::get))
        .route("/profiles/{id}/avatar", get(profiles::avatar))
        .route("/games", post(games::create).get(games::list))
        // "Play now": a game against bots, created, joined and started in one call
        .route("/games/quick", post(games::quick))
        // no login: open lobbies and invite cards (game/lobbies.rs; limits::PUBLIC_LOBBIES)
        .route("/games/public", get(games::public_lobbies))
        .route("/games/{id}/public", get(games::public_game))
        .route("/games/{id}", get(games::snapshot))
        .route("/games/{id}/join", post(games::join))
        // parcel details (address, coordinates…) of the game's BBLs: the browser's only source
        .route("/games/{id}/parcels", post(games::parcels))
        .route("/games/{id}/start", post(games::start))
        // the host calls off a lobby (deleted like an expired one: game/lifecycle.rs)
        .route("/games/{id}/cancel", post(games::cancel))
        .route("/games/{id}/flip", post(games::flip))
        // built-in bots (bots/): the host adds them to a lobby, or takes one out before the start
        .route("/games/{id}/bots", post(games::add_bots))
        .route("/games/{id}/bots/{player_id}", delete(games::remove_bot))
        // the game's events over a WebSocket (api/live.rs)
        .route("/games/{id}/live", get(live::live))
        // the webapp's dev games (local): random parcels with random states (api/dev.rs)
        .route("/dev/properties", get(dev::properties))
        // the admin page (api/admin.rs): editing characters directly
        .route("/admin/profiles", get(admin::list).post(admin::create))
        .route(
            "/admin/profiles/{id}",
            put(admin::edit).delete(admin::retire),
        )
        .route(
            "/admin/profiles/{id}/relationships",
            put(admin::relationships),
        )
        .route("/admin/profiles/{id}/avatar", post(admin::upload_avatar))
        .route(
            "/settings/mcp",
            get(settings::get_mcp).put(settings::put_mcp),
        )
        .route(
            "/games/{id}/properties/{bbl}/transfer",
            post(games::transfer),
        )
        .route(
            "/games/{id}/properties/{bbl}/{action}",
            post(games::property_action),
        )
        .route("/games/{id}/auctions", post(auctions::start))
        .route("/games/{id}/auctions/{aid}", get(auctions::get))
        .route("/games/{id}/auctions/{aid}/bids", post(auctions::bid))
        .route("/games/{id}/auctions/{aid}/pass", post(auctions::pass))
        // social (src/social/, tasks/contracts/social.md)
        .route("/games/{id}/dms", get(social::list_dms))
        .route(
            "/games/{id}/dms/{player_id}/request",
            post(social::request_dm),
        )
        .route(
            "/games/{id}/dms/{player_id}/accept",
            post(social::accept_dm),
        )
        .route(
            "/games/{id}/dms/{player_id}/decline",
            post(social::decline_dm),
        )
        .route(
            "/games/{id}/dms/{player_id}/messages",
            get(social::dm_messages).post(social::send_dm),
        )
        .route("/games/{id}/sitdowns", post(social::call_sitdown))
        .route(
            "/games/{id}/sitdowns/{sitdown_id}/accept",
            post(social::accept_sitdown),
        )
        .route(
            "/games/{id}/sitdowns/{sitdown_id}/decline",
            post(social::decline_sitdown),
        )
        .route(
            "/games/{id}/sitdowns/{sitdown_id}/leave",
            post(social::leave_sitdown),
        )
        .route(
            "/games/{id}/sitdowns/{sitdown_id}/salute",
            post(social::salute),
        )
        .route(
            "/games/{id}/sitdowns/{sitdown_id}/messages",
            get(social::sitdown_messages).post(social::send_sitdown_message),
        )
        .route("/games/{id}/crews", post(social::create_crew))
        .route("/games/{id}/crews/invites", post(social::invite_to_crew))
        .route(
            "/games/{id}/crews/invites/{invite_id}/accept",
            post(social::accept_crew_invite),
        )
        .route(
            "/games/{id}/crews/invites/{invite_id}/decline",
            post(social::decline_crew_invite),
        )
        .route("/games/{id}/crews/leave", post(social::leave_crew))
        .route("/games/{id}/crews/kick", post(social::kick_from_crew))
        .route("/games/{id}/news", get(social::news))
        .route("/games/{id}/news/clear", post(social::clear_news))
        .route("/games/{id}/status", post(social::status_card))
        // MCP for AI agents (src/mcp/): the same actions as the routes above, as tools
        // (refused with 503 while switched off: settings::mcp_gate)
        .nest_service(
            "/mcp",
            Router::new()
                .route_service("/", crate::mcp::service(state.clone()))
                .layer(middleware::from_fn_with_state(
                    state.pool.clone(),
                    settings::mcp_gate,
                )),
        )
        // unknown routes get the same JSON error shape as everything else
        .fallback(|| async { ApiError::not_found("not found") })
        // per-IP rate limit on every request, and the client's IP for the handlers (limits.rs)
        .layer(middleware::from_fn_with_state(
            state.guard.clone(),
            limits::per_ip,
        ))
        .with_state(state);
    // a request id and one log line per request (api/trace.rs)
    trace::layer(routes)
}

/// CORS for the webapp (another origin). `origins` is CORS_ORIGINS: a comma list, or unset / `*`
/// for any origin. Fine for the MVP: auth is a bearer header, never a cookie, so a foreign page
/// can't ride on a user's session. Unparseable entries are skipped (logged), never fatal.
pub fn cors(origins: Option<&str>) -> CorsLayer {
    let origins = origins
        .map(str::trim)
        .filter(|o| !o.is_empty() && *o != "*");
    let allow_origin = match origins {
        None => AllowOrigin::any(),
        Some(list) => AllowOrigin::list(
            list.split(',')
                .map(str::trim)
                .filter(|o| !o.is_empty())
                .filter_map(|o| {
                    HeaderValue::from_str(o.trim_end_matches('/'))
                        .inspect_err(|_| {
                            tracing::warn!(origin = o, "CORS_ORIGINS: skipping an invalid origin")
                        })
                        .ok()
                }),
        ),
    };
    CorsLayer::new()
        .allow_origin(allow_origin)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
}
