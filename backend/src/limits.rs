//! Abuse protection (tasks/todo.md #4): rate limits per IP and per account, and every abuse
//! constant in one place (the signup throttle and challenge are account code: auth/signup.rs).
//!
//! In-memory token buckets: the server is one process, so no Redis. They live in `AppState`
//! (`Guard`), so each test's router has its own, and tests that don't test limits run without them
//! (`Guard::off`). Only HTTP requests and MCP tool calls are limited: in-process callers (the game
//! loops, future server-side bots) call the game functions directly and never pass through here.
//!
//! - **Per IP**, every request (REST, MCP, the WebSocket's connect; not its frames): `IP`.
//! - **Per account**, REST calls that change something (any method but GET, via `CurrentAccount`)
//!   and every authenticated MCP tool call: `ACCOUNT`.
//! - The public lobby list and invite cards (`GET /games/public`, `GET /games/{id}/public`, no
//!   login), per IP on top of `IP`: `PUBLIC_LOBBIES`.
//! - Auth: logins per IP (`LOGIN`), signups per IP (`SIGNUP_HUMAN`, `SIGNUP_AGENT`, `SIGNUP_GUEST`).
//!
//! A refusal is a 429 `{ "error": "Too many … try again in N s." }` with `Retry-After`; an MCP tool
//! refused per account gets the same text as a tool error.
//!
//! **Client IP:** behind Railway the socket address is Railway's proxy; Railway documents
//! `X-Real-IP` as the client's address (docs.railway.com, Public networking → Specs and limits →
//! Request headers), so that header is read first (`CLIENT_IP_HEADER`, default `x-real-ip`; set it
//! empty when not behind a proxy that sets it, or clients could pick their own IP). We don't use
//! `X-Forwarded-For`'s first hop: clients can send their own, and proxies append to it. Without
//! the header: the socket address.

use std::collections::HashMap;
use std::hash::Hash;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderName, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use uuid::Uuid;

use crate::auth::signup::Signups;
use crate::error::ApiError;

// ---- the numbers (all in one place) ----

/// A token bucket's shape: `burst` requests at once, refilled at `per_sec`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rate {
    pub per_sec: f64,
    pub burst: f64,
}

impl Rate {
    pub const fn per_sec(per_sec: f64, burst: f64) -> Self {
        Self { per_sec, burst }
    }
    pub const fn per_hour(n: f64, burst: f64) -> Self {
        Self {
            per_sec: n / 3600.0,
            burst,
        }
    }
    pub(crate) fn scaled(self, scale: f64) -> Self {
        Self {
            per_sec: self.per_sec * scale,
            burst: (self.burst * scale).max(1.0),
        }
    }
}

/// Every request from one IP.
pub const IP: Rate = Rate::per_sec(20.0, 60.0);
/// Changes (REST non-GET) and MCP tool calls by one account.
pub const ACCOUNT: Rate = Rate::per_sec(10.0, 30.0);
/// Logins (REST and MCP) from one IP: 10 at once, then one every 6 s.
pub const LOGIN: Rate = Rate::per_sec(1.0 / 6.0, 10.0);
/// The public lobby list / invite cards (no login) from one IP: 10 at once, then one every 2 s
/// (the menu refreshes the list every 10 s).
pub const PUBLIC_LOBBIES: Rate = Rate::per_sec(0.5, 10.0);
/// At most this many lobbies in the public list (newest first).
pub const PUBLIC_LOBBIES_SHOWN: i64 = 50;
/// Human registrations from one IP: 5 an hour.
pub const SIGNUP_HUMAN: Rate = Rate::per_hour(5.0, 5.0);
/// Agent registrations (MCP register_agent, no challenge) from one IP: a full table (6) an hour.
pub const SIGNUP_AGENT: Rate = Rate::per_hour(6.0, 6.0);
/// Guest accounts ("Play now", no challenge: auth/guests.rs) from one IP: 10 an hour.
pub const SIGNUP_GUEST: Rate = Rate::per_hour(10.0, 10.0);

/// How long a registration challenge stays valid.
pub const CHALLENGE_TTL: Duration = Duration::from_secs(10 * 60);

/// A human may host at most this many open lobbies…
pub const HUMAN_OPEN_LOBBIES: i64 = 1;
/// …and play in at most this many games that haven't ended (lobbies included; not once out).
pub const HUMAN_GAMES: i64 = 3;
/// An agent: one game at a time (and one lobby).
pub const AGENT_OPEN_LOBBIES: i64 = 1;
pub const AGENT_GAMES: i64 = 1;
/// A guest: one game at a time (and one lobby).
pub const GUEST_OPEN_LOBBIES: i64 = 1;
pub const GUEST_GAMES: i64 = 1;

/// Built-in bots a host may add to one game (they don't count against anyone's caps above: each
/// is its own account, made for that game).
pub const MAX_BOTS: i64 = 8;

/// Lobbies not started within this long are deleted by the game-over loop (LOBBY_TTL_HOURS).
pub const LOBBY_TTL_HOURS: i64 = 2;

/// Guest accounts in no game and idle (no session seen) this long are deleted by the game-over
/// loop (GUEST_IDLE_HOURS).
pub const GUEST_IDLE_HOURS: i64 = 24;

// ---- token buckets ----

struct Bucket {
    tokens: f64,
    at: Instant,
}

/// One token bucket per key (an IP, an account).
pub struct Limiter<K> {
    rate: Rate,
    buckets: Mutex<HashMap<K, Bucket>>,
}

/// Buckets kept before idle (full) ones are dropped.
const PRUNE_ABOVE: usize = 10_000;

impl<K: Eq + Hash + Clone> Limiter<K> {
    pub fn new(rate: Rate) -> Self {
        Self {
            rate,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Takes one token for `key` at `now`; Err(how long until one is free) if there's none.
    pub fn take(&self, key: &K, now: Instant) -> Result<(), Duration> {
        let Rate { per_sec, burst } = self.rate;
        let mut buckets = self.buckets.lock().expect("limiter lock");
        if buckets.len() > PRUNE_ABOVE {
            // A bucket that has refilled is the same as no bucket.
            buckets.retain(|_, b| {
                b.tokens + now.saturating_duration_since(b.at).as_secs_f64() * per_sec < burst
            });
        }
        let bucket = buckets.entry(key.clone()).or_insert(Bucket {
            tokens: burst,
            at: now,
        });
        let elapsed = now.saturating_duration_since(bucket.at).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * per_sec).min(burst);
        bucket.at = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            Err(Duration::from_secs_f64((1.0 - bucket.tokens) / per_sec))
        }
    }
}

/// The 429 for a refusal: "<what>: try again in N s." (N rounded up, at least 1), with Retry-After.
pub fn too_many(what: &str, wait: Duration) -> ApiError {
    let secs = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
    let secs = secs.max(1);
    let unit = if secs == 1 { "second" } else { "seconds" };
    ApiError::new(
        StatusCode::TOO_MANY_REQUESTS,
        format!("{what}: try again in {secs} {unit}."),
    )
    .retry_after(secs)
}

// ---- the guard ----

/// The limits and the signup checks one server (or one test router) enforces.
pub struct Guard {
    /// None: no rate limits at all (tests that don't test them; RATE_LIMIT_SCALE=0).
    limits: Option<Limits>,
    /// Signups: the per-IP throttle and the challenge.
    pub signups: Signups,
    /// The header with the client's IP (CLIENT_IP_HEADER); None = the socket address only.
    ip_header: Option<HeaderName>,
}

struct Limits {
    ip: Limiter<IpAddr>,
    account: Limiter<Uuid>,
    public_lobbies: Limiter<IpAddr>,
}

impl Guard {
    /// From the environment (main): RATE_LIMIT_SCALE (default 1; 0 turns the rate limits off,
    /// e.g. for a load test; the challenge stays), CLIENT_IP_HEADER, CHALLENGE_SECRET.
    pub fn from_env() -> Arc<Self> {
        let scale = std::env::var("RATE_LIMIT_SCALE")
            .ok()
            .and_then(|v| {
                let parsed = v.trim().parse::<f64>().ok().filter(|s| *s >= 0.0);
                if parsed.is_none() {
                    tracing::warn!(value = %v, "RATE_LIMIT_SCALE isn't a number >= 0; using 1");
                }
                parsed
            })
            .unwrap_or(1.0);
        let ip_header = match std::env::var("CLIENT_IP_HEADER") {
            Err(_) => Some(HeaderName::from_static("x-real-ip")),
            Ok(v) if v.trim().is_empty() => None,
            Ok(v) => HeaderName::try_from(v.trim().to_lowercase())
                .inspect_err(|_| tracing::warn!(value = %v, "CLIENT_IP_HEADER isn't a header name; using the socket address"))
                .ok(),
        };
        Arc::new(Self::new(scale, ip_header, Signups::from_env(scale)))
    }

    pub fn new(scale: f64, ip_header: Option<HeaderName>, signups: Signups) -> Self {
        let limits = (scale > 0.0).then(|| Limits {
            ip: Limiter::new(IP.scaled(scale)),
            account: Limiter::new(ACCOUNT.scaled(scale)),
            public_lobbies: Limiter::new(PUBLIC_LOBBIES.scaled(scale)),
        });
        Self {
            limits,
            signups,
            ip_header,
        }
    }

    /// No rate limits, no signup throttle, no challenge: for tests about something else.
    #[cfg(test)]
    pub fn off() -> Arc<Self> {
        Arc::new(Self::new(0.0, None, Signups::off()))
    }

    pub fn rate_limits_on(&self) -> bool {
        self.limits.is_some()
    }

    pub fn ip_header(&self) -> Option<&str> {
        self.ip_header.as_ref().map(HeaderName::as_str)
    }

    /// The caller's IP: the proxy header if configured and present, else the socket address.
    pub fn client_ip(&self, headers: &HeaderMap, socket: Option<SocketAddr>) -> Option<IpAddr> {
        let from_header = self.ip_header.as_ref().and_then(|name| {
            headers
                .get(name)?
                .to_str()
                .ok()?
                .split(',')
                .next()?
                .trim()
                .parse()
                .ok()
        });
        from_header.or(socket.map(|s| s.ip()))
    }

    /// One action by `account` (a REST change or an MCP tool call).
    pub fn account_action(&self, account: Uuid) -> Result<(), ApiError> {
        let Some(limits) = &self.limits else {
            return Ok(());
        };
        limits
            .account
            .take(&account, Instant::now())
            .map_err(|wait| {
                tracing::info!(%account, "rate limited (account)");
                too_many("Too many actions from your account", wait)
            })
    }

    /// One read of the public lobby list or an invite card from `ip` (unknown IP: not limited).
    pub fn public_lobbies(&self, ip: Option<IpAddr>) -> Result<(), ApiError> {
        let (Some(limits), Some(ip)) = (&self.limits, ip) else {
            return Ok(());
        };
        limits
            .public_lobbies
            .take(&ip, Instant::now())
            .map_err(|wait| {
                tracing::info!("rate limited (public lobbies)");
                too_many("Too many lobby list requests from your address", wait)
            })
    }
}

/// The caller's IP, put on every request by `per_ip` (MCP tools read it from the request parts).
/// None when unknown (requests in tests).
#[derive(Debug, Clone, Copy)]
pub struct ClientIp(pub Option<IpAddr>);

/// Middleware on every route: works out the client IP (`ClientIp`), then takes one token from
/// its bucket. The health check (`GET /`, Railway's) is never limited.
pub async fn per_ip(State(guard): State<Arc<Guard>>, mut request: Request, next: Next) -> Response {
    let socket = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0);
    let ip = guard.client_ip(request.headers(), socket);
    request.extensions_mut().insert(ClientIp(ip));
    let health = request.method() == Method::GET && request.uri().path() == "/";
    if let (Some(limits), Some(ip), false) = (&guard.limits, ip, health)
        && let Err(wait) = limits.ip.take(&ip, Instant::now())
    {
        tracing::info!("rate limited (ip)");
        return too_many("Too many requests from your address", wait).into_response();
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bucket_allows_its_burst_then_refills_at_its_rate() {
        let limiter = Limiter::new(Rate::per_sec(2.0, 3.0));
        let t0 = Instant::now();
        for _ in 0..3 {
            assert!(limiter.take(&"a", t0).is_ok());
        }
        let wait = limiter.take(&"a", t0).unwrap_err();
        assert!((wait.as_secs_f64() - 0.5).abs() < 1e-6, "{wait:?}");
        // other keys have their own bucket
        assert!(limiter.take(&"b", t0).is_ok());
        // half a second later: one token back, not more
        let t1 = t0 + Duration::from_millis(500);
        assert!(limiter.take(&"a", t1).is_ok());
        assert!(limiter.take(&"a", t1).is_err());
        // a long pause refills to the burst, never above it
        let t2 = t1 + Duration::from_secs(60);
        for _ in 0..3 {
            assert!(limiter.take(&"a", t2).is_ok());
        }
        assert!(limiter.take(&"a", t2).is_err());
    }

    #[test]
    fn an_hourly_bucket_says_how_long_to_wait() {
        let limiter = Limiter::new(SIGNUP_HUMAN);
        let t0 = Instant::now();
        for _ in 0..5 {
            limiter.take(&1, t0).unwrap();
        }
        let wait = limiter.take(&1, t0).unwrap_err();
        assert_eq!(wait.as_secs(), 720); // 5 an hour: one every 12 minutes
        let err = too_many("Too many signups from your address", wait);
        assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            err.message,
            "Too many signups from your address: try again in 720 seconds."
        );
    }

    #[test]
    fn idle_buckets_are_pruned() {
        let limiter = Limiter::new(Rate::per_sec(1.0, 1.0));
        let t0 = Instant::now();
        for i in 0..=PRUNE_ABOVE {
            limiter.take(&i, t0).unwrap();
        }
        // a second later every bucket has refilled: the next take drops them all but its own
        limiter
            .take(&usize::MAX, t0 + Duration::from_secs(2))
            .unwrap();
        assert_eq!(limiter.buckets.lock().unwrap().len(), 1);
    }

    #[test]
    fn the_client_ip_comes_from_the_proxy_header_then_the_socket() {
        let guard = Guard::new(
            1.0,
            Some(HeaderName::from_static("x-real-ip")),
            Signups::off(),
        );
        let socket: SocketAddr = "10.0.0.1:5000".parse().unwrap();
        let mut headers = HeaderMap::new();
        assert_eq!(
            guard.client_ip(&headers, Some(socket)),
            Some("10.0.0.1".parse().unwrap())
        );
        headers.insert("x-real-ip", "203.0.113.7".parse().unwrap());
        assert_eq!(
            guard.client_ip(&headers, Some(socket)),
            Some("203.0.113.7".parse().unwrap())
        );
        headers.insert("x-real-ip", "not an ip".parse().unwrap());
        assert_eq!(
            guard.client_ip(&headers, Some(socket)),
            Some("10.0.0.1".parse().unwrap())
        );
        // without a configured header it's never read
        let direct = Guard::new(1.0, None, Signups::off());
        headers.insert("x-real-ip", "203.0.113.7".parse().unwrap());
        assert_eq!(
            direct.client_ip(&headers, Some(socket)),
            Some("10.0.0.1".parse().unwrap())
        );
    }
}
