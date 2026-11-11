use std::{env, net::SocketAddr, sync::Arc, time::Duration};

use axum_server::tls_rustls::RustlsConfig;

mod admin;
mod api;
mod auth;
mod db;
mod entities;
mod error;
mod game;
mod mcp;
mod parcel_api;
mod social;
#[cfg(test)]
mod tests;

#[tokio::main]
async fn main() {
    // .env is for local dev; deployed environments (Railway) set real env vars instead.
    dotenvy::dotenv().ok();
    let database_url =
        env::var("DATABASE_URL").expect("DATABASE_URL must be set (see .env.example)");
    let pool = db::connect(&database_url)
        .await
        .expect("failed to connect to or migrate the database");
    let parcel_url = env::var("PARCEL_URL").unwrap_or_else(|_| "http://localhost:4000".into());
    let parcels: Arc<dyn parcel_api::ParcelApi> =
        Arc::new(parcel_api::HttpParcelApi::new(&parcel_url));
    tokio::spawn(game::market::run(pool.clone(), parcels.clone()));
    tokio::spawn(game::game_over::run(pool.clone(), game_over_grace()));
    // Realtime: committed events pushed by Postgres (LISTEN/NOTIFY) to the WebSocket and MCP.
    game::events::start_listener(&database_url);
    tokio::spawn(game::presence::run(pool.clone()));
    let app = api::router(api::AppState { pool, parcels })
        .layer(api::cors(env::var("CORS_ORIGINS").ok().as_deref()));

    let port: u16 = env::var("PORT")
        .map(|p| p.parse().expect("PORT must be a port number"))
        .unwrap_or(8080);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));

    // HTTPS when given a certificate; plain HTTP otherwise (e.g. behind Railway, which terminates TLS).
    match (env::var("TLS_CERT_PATH"), env::var("TLS_KEY_PATH")) {
        (Ok(cert), Ok(key)) => {
            let tls = RustlsConfig::from_pem_file(cert, key)
                .await
                .expect("failed to load the TLS certificate/key");
            println!("Server running on https://{addr}");
            let handle = axum_server::Handle::new();
            let on_signal = handle.clone();
            tokio::spawn(async move {
                shutdown_signal().await;
                on_signal.graceful_shutdown(Some(Duration::from_secs(10)));
            });
            axum_server::bind_rustls(addr, tls)
                .handle(handle)
                .serve(app.into_make_service())
                .await
                .unwrap();
        }
        _ => {
            println!("Server running on http://{addr}");
            let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await
                .unwrap();
        }
    }
    println!("Server stopped");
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
                eprintln!(
                    "GAME_OVER_GRACE_SECONDS={v:?} isn't a number of seconds; using {DEFAULT}"
                );
                DEFAULT
            }),
    };
    chrono::Duration::seconds(secs)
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
    println!("Shutting down: finishing in-flight requests");
    mcp::shutdown(); // close agents' open MCP streams so they don't hold the shutdown up
    api::live::shutdown(); // and the game WebSockets (1001: clients reconnect to the new copy)
}
