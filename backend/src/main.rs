use std::{env, net::SocketAddr, sync::Arc, time::Duration};

use axum_server::tls_rustls::RustlsConfig;

mod api;
mod auth;
mod db;
mod entities;
mod error;
mod games;
mod market;
#[allow(non_snake_case)] // the folder's name; the module is the parcel API client
mod parcelAPI;
mod rules;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_games;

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
    let parcels: Arc<dyn parcelAPI::ParcelApi> =
        Arc::new(parcelAPI::HttpParcelApi::new(&parcel_url));
    tokio::spawn(market::run(pool.clone(), parcels.clone()));
    let app = api::router(api::AppState { pool, parcels });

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

// Resolves on Ctrl-C or SIGTERM. In a container the server is PID 1, which ignores SIGTERM unless it
// handles it, so without this a redeploy's old copy keeps running until the platform force-kills it.
async fn shutdown_signal() {
    let ctrl_c = async { tokio::signal::ctrl_c().await.expect("failed to listen for Ctrl-C") };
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
}
