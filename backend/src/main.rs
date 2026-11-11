use std::net::SocketAddr;

use axum::{Router, routing::get};

mod api;
use api::root_handler;

#[tokio::main]
async fn main() {
    // Build the router with a single route
    let app = Router::new().route("/", get(root_handler));

    // Define the address to listen on
    let addr = SocketAddr::from(([0, 0, 0, 0], 8080));
    println!("Server running on http://{}", addr);

    // Run the server with hyper/tokio
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
