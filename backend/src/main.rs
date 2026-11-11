use std::{env, net::SocketAddr};

use axum_server::tls_rustls::RustlsConfig;

mod api;
mod auth;
mod db;
mod entities;
mod error;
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
    let app = api::router(pool);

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
            axum_server::bind_rustls(addr, tls)
                .serve(app.into_make_service())
                .await
                .unwrap();
        }
        _ => {
            println!("Server running on http://{addr}");
            let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
            axum::serve(listener, app).await.unwrap();
        }
    }
}
