//! Logging (logging.rs, api/trace.rs): one line per request with the request id, and the hard
//! redaction rule: no password or session token reaches the logs, wherever it was sent (the
//! WebSocket's `?token=`, the Authorization header, a JSON body, the MCP `session_token` argument).

use std::cell::RefCell;
use std::io;
use std::sync::{Arc, Mutex, Once};

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio_tungstenite::connect_async;
use tower::ServiceExt;
use tracing_subscriber::EnvFilter;

use crate::api::{self, AppState};
use crate::game::{self, NewGame};
use crate::logging::json_subscriber;
use crate::parcel_api::fake::FakeParcels;
use crate::tests::mcp::{Client, mcp_on};
use crate::tests::{call, human, test_pool, token, unique_username};

/// Everything logged on this thread while the guard lives (the tests run on a current-thread
/// runtime, so the server tasks they spawn log here too), as JSON lines. Everything is on, at trace,
/// except rmcp, which is held at warn as in the defaults (logging.rs says why).
#[derive(Clone, Default)]
pub(crate) struct Captured(Arc<Mutex<Vec<u8>>>);

impl io::Write for Captured {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// One process-wide test subscriber, installed once, writing each line to the buffer of the test
// running on that thread (none → dropped). Per-test `set_default` subscribers were flaky: tracing
// caches "is anyone listening?" per log site and the max level globally, and tests starting and
// ending in parallel kept invalidating those caches, so lines went missing at random.
thread_local! {
    static CAPTURE: RefCell<Option<Captured>> = const { RefCell::new(None) };
}

struct ThreadWriter;

impl io::Write for ThreadWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        CAPTURE.with(|c| {
            if let Some(captured) = &*c.borrow() {
                captured.0.lock().unwrap().extend_from_slice(buf);
            }
        });
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Stops capturing on this thread when dropped.
pub(crate) struct CaptureGuard;

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        CAPTURE.with(|c| *c.borrow_mut() = None);
    }
}

impl Captured {
    pub(crate) fn start(&self) -> CaptureGuard {
        static INSTALL: Once = Once::new();
        INSTALL.call_once(|| {
            tracing::subscriber::set_global_default(json_subscriber(
                EnvFilter::new("trace,rmcp=warn"),
                || ThreadWriter,
            ))
            .expect("no other global subscriber in tests");
        });
        CAPTURE.with(|c| *c.borrow_mut() = Some(self.clone()));
        CaptureGuard
    }
    pub(crate) fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
    fn lines(&self) -> Vec<Value> {
        self.text()
            .lines()
            .map(|l| serde_json::from_str(l).expect("every line is JSON"))
            .collect()
    }
}

#[tokio::test]
async fn request_lines_carry_the_route_status_request_id_and_account() {
    let pool = test_pool().await;
    let app = api::router(AppState {
        pool: pool.clone(),
        parcels: Arc::new(FakeParcels::new()),
        guard: crate::limits::Guard::off(),
    });
    let account = human(&pool).await;
    let token = token(&pool, &account).await;
    let logs = Captured::default();
    let _guard = logs.start();

    let req = Request::get("/me")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header("x-request-id", "test-request-id-1")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["x-request-id"], "test-request-id-1"); // kept and returned
    // None sent: one is made up and returned.
    let res = app
        .clone()
        .oneshot(Request::get("/nope").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let generated = res.headers()["x-request-id"].to_str().unwrap().to_owned();
    assert!(!generated.is_empty());

    let lines = logs.lines();
    let request_line = |id: &str| {
        lines
            .iter()
            .find(|l| l["message"] == "request" && l["request_id"] == id)
            .unwrap_or_else(|| panic!("no request line for {id} in {lines:#?}"))
            .clone()
    };
    let me = request_line("test-request-id-1");
    assert_eq!(me["level"], "info");
    assert_eq!(me["method"], "GET");
    assert_eq!(me["route"], "/me");
    assert_eq!(me["status"], 200);
    assert_eq!(me["account_id"], account.id.to_string());
    assert!(me["latency_ms"].is_number());
    assert!(me["timestamp"].is_string() && me["target"].is_string());
    let nope = request_line(&generated);
    assert_eq!(nope["status"], 404);
    assert_eq!(nope["route"], "(unmatched)");
    assert_eq!(nope["path"], "/nope");
}

#[tokio::test]
async fn no_password_or_session_token_reaches_the_logs() {
    let pool = test_pool().await;
    let fake = Arc::new(FakeParcels::new());
    let app = api::router(AppState {
        pool: pool.clone(),
        parcels: fake.clone(),
        guard: crate::limits::Guard::off(),
    });
    let host = human(&pool).await;
    let game = game::create_game(&pool, &host, NewGame::default())
        .await
        .unwrap();
    game::join_game(&pool, fake.as_ref(), &host, game.id)
        .await
        .unwrap();
    let (username, password) = (unique_username(), "pw-SECRET-7f3a91".to_owned());
    let logs = Captured::default();
    let _guard = logs.start();

    // A password in a register / login body, and one of the wrong type (its error quotes it).
    let body = json!({ "username": username, "password": password });
    let (status, _) = call(
        &app,
        axum::http::Method::POST,
        "/auth/register",
        None,
        Some(body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, login) = call(
        &app,
        axum::http::Method::POST,
        "/auth/login",
        None,
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let login_token = login["token"].as_str().unwrap().to_owned();
    let (status, _) = call(
        &app,
        axum::http::Method::POST,
        "/auth/login",
        None,
        Some(json!({ "username": username, "password": 987_654_321_123u64 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // The Authorization header.
    let (status, _) = call(
        &app,
        axum::http::Method::GET,
        "/me",
        Some(&login_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // The WebSocket's ?token= (on a real server: an upgrade needs a connection), plus a bearer
    // header that isn't a session.
    let host_token = token(&pool, &host).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = app.clone();
    tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let mut req =
        tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(format!(
            "ws://{addr}/games/{}/live?token={host_token}&after=0",
            game.id
        ))
        .unwrap();
    req.headers_mut().insert(
        header::AUTHORIZATION,
        "Bearer header-SECRET-c0ffee".parse().unwrap(),
    );
    let (mut ws, _) = connect_async(req).await.unwrap();
    let ready = loop {
        let frame = ws.next().await.unwrap().unwrap();
        let frame: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
        if frame["type"] == "ready" {
            break frame;
        }
    };
    assert!(ready["payload"]["last_event_id"].is_number());
    ws.close(None).await.unwrap();
    while ws.next().await.is_some() {} // until the server has seen the close

    // The MCP `session_token` argument.
    let _mcp = mcp_on(&pool).await;
    let (mut client, _) = Client::connect(&app, None).await;
    let me = client
        .call("list_games", json!({ "session_token": login_token }))
        .await;
    assert!(me.is_ok(), "{me:?}");
    // Let the server task log the socket's close.
    for _ in 0..50 {
        if logs.text().contains("websocket closed") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let text = logs.text();
    for secret in [
        password.as_str(),
        "987654321123",
        &login_token,
        &host_token,
        "header-SECRET-c0ffee",
    ] {
        assert!(!text.contains(secret), "{secret} is in the logs:\n{text}");
    }
    // ...while the lines are there, with ids.
    let lines = logs.lines();
    let has = |message: &str| lines.iter().any(|l| l["message"] == message);
    for message in [
        "logged in",
        "websocket connected",
        "websocket closed",
        "tool call",
    ] {
        assert!(has(message), "no {message:?} line in:\n{text}");
    }
    assert!(lines.iter().any(|l| l["message"] == "request"
        && l["route"] == "/games/{id}/live"
        && l["status"] == 101));
    let tool = lines.iter().find(|l| l["message"] == "tool call").unwrap();
    assert_eq!(tool["tool"], "list_games");
    assert_eq!(tool["ok"], true);
    assert!(tool["account_id"].is_string());
}
