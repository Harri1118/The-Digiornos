use std::{env, net::SocketAddr, sync::Arc, time::Duration};

use axum_server::tls_rustls::RustlsConfig;

mod admin;
mod api;
mod auth;
mod bots;
mod db;
mod entities;
mod error;
mod game;
mod limits;
mod logging;
mod mcp;
mod parcel_api;
mod parcel_store;
mod social;
#[cfg(test)]
mod tests;

#[tokio::main]
async fn main() {
    // .env is for local dev; deployed environments (Railway) set real env vars instead.
    dotenvy::dotenv().ok();
    logging::init(); // RUST_LOG, LOG_FORMAT (logging.rs); panics are logged from here on
    let database_url =
        env::var("DATABASE_URL").expect("DATABASE_URL must be set (see .env.example)");
    let pool = db::connect(&database_url)
        .await
        .expect("failed to connect to or migrate the database");
    let parcel_url = env::var("PARCEL_URL").unwrap_or_else(|_| "http://localhost:4000".into());
    let grace = game_over_grace();
    let lobby_ttl = hours_from_env("LOBBY_TTL_HOURS", limits::LOBBY_TTL_HOURS);
    let guest_idle = hours_from_env("GUEST_IDLE_HOURS", limits::GUEST_IDLE_HOURS);
    // Parcels that enter a game are saved to the backend's own SQLite file and served from there.
    let parcel_db_path =
        env::var("PARCEL_DB_PATH").unwrap_or_else(|_| "data/parcels.sqlite".into());
    let parcel_store = parcel_store::ParcelStore::open(std::path::Path::new(&parcel_db_path))
        .await
        .unwrap_or_else(|e| panic!("failed to open the parcel store at {parcel_db_path}: {e}"));
    let storing = parcel_store::storing::StoringParcelApi::new(
        parcel_store,
        Arc::new(parcel_api::HttpParcelApi::new(&parcel_url)),
        pool.clone(),
    );
    // Index the games in Postgres the store doesn't know yet (e.g. a file from before the index).
    if let Err(err) = storing.sync_games().await {
        tracing::error!(error = %err, "parcel store backfill failed (lookups fetch what's missing)");
    }
    let parcels_stored = storing.count().await;
    let parcels: Arc<dyn parcel_api::ParcelApi> = Arc::new(storing);
    tokio::spawn(game::market::run(pool.clone(), parcels.clone()));
    tokio::spawn(game::game_over::run(
        pool.clone(),
        parcels.clone(),
        grace,
        lobby_ttl,
        guest_idle,
    ));
    // Realtime: committed events pushed by Postgres (LISTEN/NOTIFY) to the WebSocket and MCP.
    game::events::start_listener(&database_url);
    tokio::spawn(game::presence::run(pool.clone()));
    // Built-in bots: the server plays them through the same game functions (bots/play.rs).
    tokio::spawn(bots::play::run(pool.clone(), parcels.clone()));
    let cors_origins = env::var("CORS_ORIGINS").ok();
    let port: u16 = env::var("PORT")
        .map(|p| p.parse().expect("PORT must be a port number"))
        .unwrap_or(8080);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let tls = env::var("TLS_CERT_PATH").is_ok() && env::var("TLS_KEY_PATH").is_ok();
    let guard = limits::Guard::from_env();
    log_startup(
        &pool,
        port,
        tls,
        cors_origins.as_deref(),
        &parcel_url,
        (&parcel_db_path, parcels_stored),
        (grace, lobby_ttl, guest_idle),
        &guard,
    )
    .await;
    let app = api::router(api::AppState {
        pool,
        parcels,
        guard,
    })
    .layer(api::cors(cors_origins.as_deref()));
    // The socket address: the client IP when no proxy header says otherwise (limits.rs).
    let app = app.into_make_service_with_connect_info::<SocketAddr>();

    // HTTPS when given a certificate; plain HTTP otherwise (e.g. behind Railway, which terminates TLS).
    match (env::var("TLS_CERT_PATH"), env::var("TLS_KEY_PATH")) {
        (Ok(cert), Ok(key)) => {
            let tls = RustlsConfig::from_pem_file(cert, key)
                .await
                .expect("failed to load the TLS certificate/key");
            tracing::info!(%addr, "listening (https)");
            let handle = axum_server::Handle::new();
            let on_signal = handle.clone();
            tokio::spawn(async move {
                shutdown_signal().await;
                on_signal.graceful_shutdown(Some(Duration::from_secs(10)));
            });
            axum_server::bind_rustls(addr, tls)
                .handle(handle)
                .serve(app)
                .await
                .unwrap();
        }
        _ => {
            tracing::info!(%addr, "listening (http)");
            let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await
                .unwrap();
        }
    }
    tracing::info!("server stopped");
}

/// One line with how this copy is set up (never a secret's value: ADMIN_USERNAMES is a count,
/// the parcel API just its host).
#[allow(clippy::too_many_arguments)]
async fn log_startup(
    pool: &sqlx::PgPool,
    port: u16,
    tls: bool,
    cors_origins: Option<&str>,
    parcel_url: &str,
    (parcel_db, parcels_stored): (&str, i64),
    (grace, lobby_ttl, guest_idle): (chrono::Duration, chrono::Duration, chrono::Duration),
    guard: &limits::Guard,
) {
    let (migrations, latest_migration): (i64, Option<i64>) =
        sqlx::query_as("SELECT count(*), max(version) FROM _sqlx_migrations WHERE success")
            .fetch_one(pool)
            .await
            .unwrap_or((0, None));
    let mcp_enabled = match api::settings::mcp_enabled(pool).await {
        Ok(on) => {
            if on {
                "on"
            } else {
                "off"
            }
        }
        Err(_) => "unknown",
    };
    let cors = match cors_origins.map(str::trim) {
        None | Some("") | Some("*") => "any origin".to_owned(),
        Some(list) => format!(
            "{} origin(s)",
            list.split(',').filter(|o| !o.trim().is_empty()).count()
        ),
    };
    let admins = env::var("ADMIN_USERNAMES")
        .unwrap_or_default()
        .split(',')
        .filter(|name| !name.trim().is_empty())
        .count();
    let parcel_api = reqwest::Url::parse(parcel_url)
        .ok()
        .and_then(|u| {
            Some(format!(
                "{}{}",
                u.host_str()?,
                u.port().map(|p| format!(":{p}")).unwrap_or_default()
            ))
        })
        .unwrap_or_else(|| "(unparseable PARCEL_URL)".into());
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        commit = env::var("RAILWAY_GIT_COMMIT_SHA")
            .ok()
            .map(|sha| sha.chars().take(7).collect::<String>()),
        port,
        tls,
        mcp = mcp_enabled,
        cors,
        admins,
        parcel_api,
        parcel_db,
        parcels_stored,
        migrations,
        latest_migration,
        db_pool_max = pool.options().get_max_connections(),
        game_over_grace_seconds = grace.num_seconds(),
        lobby_ttl_hours = lobby_ttl.num_hours(),
        guest_idle_hours = guest_idle.num_hours(),
        rate_limits = guard.rate_limits_on(),
        client_ip_header = guard.ip_header(),
        "starting"
    );
}

/// How long an ended game stays (so clients can show the standings) before it's deleted:
/// GAME_OVER_GRACE_SECONDS, default 120. A bad value falls back to the default rather than stop a deploy.
fn game_over_grace() -> chrono::Duration {
    const DEFAULT: i64 = 120;
    let secs = match env::var("GAME_OVER_GRACE_SECONDS") {
        Err(_) => DEFAULT,
        Ok(v) => v
            .trim()
            .parse()
            .ok()
            .filter(|s: &i64| *s >= 0)
            .unwrap_or_else(|| {
                tracing::warn!(
                    value = %v,
                    default = DEFAULT,
                    "GAME_OVER_GRACE_SECONDS isn't a number of seconds; using the default"
                );
                DEFAULT
            }),
    };
    chrono::Duration::seconds(secs)
}

/// A number of hours from `var`, else `default`; a bad value falls back to the default. For the
/// game-over loop: LOBBY_TTL_HOURS (how long a lobby may wait to be started before it's deleted)
/// and GUEST_IDLE_HOURS (how long a guest in no game may be idle before it's deleted).
fn hours_from_env(var: &str, default: i64) -> chrono::Duration {
    let hours = match env::var(var) {
        Err(_) => default,
        Ok(v) => v.trim().parse().ok().filter(|h: &i64| *h > 0).unwrap_or_else(|| {
            tracing::warn!(var, value = %v, default, "not a number of hours (> 0); using the default");
            default
        }),
    };
    chrono::Duration::hours(hours)
}

// Resolves on Ctrl-C or SIGTERM. In a container the server is PID 1, which ignores SIGTERM unless it
// handles it, so without this a redeploy's old copy keeps running until the platform force-kills it.
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to listen for Ctrl-C")
    };
    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to listen for SIGTERM")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
    tracing::info!("shutting down: finishing in-flight requests");
    mcp::shutdown(); // close agents' open MCP streams so they don't hold the shutdown up
    api::live::shutdown(); // and the game WebSockets (1001: clients reconnect to the new copy)
}
