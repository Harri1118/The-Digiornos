//! Logging (tasks/backend-plan.md, "Logging"): `tracing` with an `EnvFilter` from RUST_LOG, written to
//! stdout as JSON lines (Railway) or compact text (local), plus a panic hook. LOG_FORMAT picks the
//! format (`json` | `text`); unset, it's JSON on Railway (RAILWAY_ENVIRONMENT is set) and text elsewhere.
//!
//! Redaction is by construction: nothing here logs requests, headers or bodies. Callers log ids,
//! counts and lengths, never passwords, session tokens or message contents.

use std::fmt;
use std::io;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::{Event, Instrument, Subscriber};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::format::{JsonFields, Writer};
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, FormattedFields, MakeWriter};
use tracing_subscriber::registry::LookupSpan;

use crate::entities::account::Account;

/// RUST_LOG when it's unset. rmcp is held at warn: at info it logs MCP session ids, which act as
/// logins here (mcp/mod.rs), and at debug whole messages, tool arguments included.
pub const DEFAULT_FILTER_LOCAL: &str = "info,backend=debug,rmcp=warn";
pub const DEFAULT_FILTER_RAILWAY: &str = "info,rmcp=warn";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Text,
}

impl Format {
    /// LOG_FORMAT, else JSON on Railway and text elsewhere. An unknown value falls back (and says so).
    fn from_env() -> (Self, Option<String>) {
        let railway = std::env::var_os("RAILWAY_ENVIRONMENT").is_some();
        let default = if railway { Self::Json } else { Self::Text };
        match std::env::var("LOG_FORMAT").ok().as_deref().map(str::trim) {
            None | Some("") => (default, None),
            Some(v) if v.eq_ignore_ascii_case("json") => (Self::Json, None),
            Some(v)
                if ["text", "pretty", "compact"]
                    .iter()
                    .any(|t| v.eq_ignore_ascii_case(t)) =>
            {
                (Self::Text, None)
            }
            Some(v) => (default, Some(v.to_owned())),
        }
    }
}

/// Installs the global subscriber and the panic hook. Call first thing in main (after .env).
pub fn init() {
    let (format, bad_format) = Format::from_env();
    let railway = std::env::var_os("RAILWAY_ENVIRONMENT").is_some();
    let default = if railway {
        DEFAULT_FILTER_RAILWAY
    } else {
        DEFAULT_FILTER_LOCAL
    };
    let (filter, bad_filter) = match std::env::var("RUST_LOG") {
        Ok(v) if !v.trim().is_empty() => match EnvFilter::try_new(&v) {
            Ok(filter) => (filter, None),
            Err(err) => (EnvFilter::new(default), Some(err.to_string())),
        },
        _ => (EnvFilter::new(default), None),
    };
    match format {
        Format::Json => {
            tracing::subscriber::set_global_default(json_subscriber(filter, io::stdout))
        }
        Format::Text => tracing::subscriber::set_global_default(
            tracing_subscriber::fmt()
                .compact()
                .with_env_filter(filter)
                .with_writer(io::stdout)
                .finish(),
        ),
    }
    .expect("a global logger was already set");
    std::panic::set_hook(Box::new(log_panic));
    if let Some(v) = bad_format {
        tracing::warn!(value = %v, "LOG_FORMAT isn't json or text; using the default");
    }
    if let Some(err) = bad_filter {
        tracing::warn!(error = %err, default, "RUST_LOG doesn't parse; using the default");
    }
}

/// The JSON-lines subscriber (also what the redaction test captures).
pub fn json_subscriber<W>(filter: EnvFilter, writer: W) -> impl Subscriber + Send + Sync
where
    W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
{
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .fmt_fields(JsonFields::new())
        .event_format(JsonLines)
        .with_writer(writer)
        .finish()
}

/// One JSON object per line, flat so Railway's log explorer can filter on every key
/// (`@level:error`, `@request_id:…`, `@game_id:…`): `timestamp`, `level` (lowercase), `message`,
/// `target`, `span` (the innermost span's name), then the fields of every enclosing span, outermost
/// first, then the event's own fields (which win a name clash).
struct JsonLines;

impl<S, N> FormatEvent<S, N> for JsonLines
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let meta = event.metadata();
        let mut line = Map::new();
        line.insert(
            "timestamp".into(),
            chrono::Utc::now()
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                .into(),
        );
        line.insert("level".into(), meta.level().as_str().to_lowercase().into());
        line.insert("target".into(), meta.target().into());
        if let Some(scope) = ctx.event_scope() {
            for span in scope.from_root() {
                line.insert("span".into(), span.name().into());
                let extensions = span.extensions();
                // JsonFields stores a span's fields as a JSON object (empty string when it has none).
                if let Some(fields) = extensions.get::<FormattedFields<N>>()
                    && let Ok(Value::Object(fields)) = serde_json::from_str::<Value>(fields)
                {
                    line.extend(fields);
                }
            }
        }
        event.record(&mut JsonVisitor(&mut line));
        line.entry("message").or_insert_with(|| "".into());
        writeln!(
            writer,
            "{}",
            serde_json::to_string(&line).map_err(|_| fmt::Error)?
        )
    }
}

struct JsonVisitor<'a>(&'a mut Map<String, Value>);

impl Visit for JsonVisitor<'_> {
    fn record_f64(&mut self, field: &Field, value: f64) {
        self.0.insert(field.name().into(), value.into());
    }
    fn record_i64(&mut self, field: &Field, value: i64) {
        self.0.insert(field.name().into(), value.into());
    }
    fn record_u64(&mut self, field: &Field, value: u64) {
        self.0.insert(field.name().into(), value.into());
    }
    fn record_bool(&mut self, field: &Field, value: bool) {
        self.0.insert(field.name().into(), value.into());
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().into(), value.into());
    }
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        // `message` arrives as fmt::Arguments, whose Debug is the formatted text.
        self.0
            .insert(field.name().into(), format!("{value:?}").into());
    }
}

/// Panics (any thread, tokio tasks too) as one error line with where they happened.
fn log_panic(info: &std::panic::PanicHookInfo<'_>) {
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("(non-string panic payload)");
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
    let thread = std::thread::current();
    let backtrace = std::backtrace::Backtrace::capture(); // only with RUST_BACKTRACE set
    let backtrace = (backtrace.status() == std::backtrace::BacktraceStatus::Captured)
        .then(|| backtrace.to_string());
    tracing::error!(
        panic.message = message,
        panic.location = location,
        thread = thread.name().unwrap_or("unnamed"),
        backtrace,
        "panic"
    );
}

/// Puts the caller's account on the current span (the HTTP request's, or an MCP tool call's):
/// its id, and the character for agents. Spans without those fields ignore it.
pub fn record_account(account: &Account) {
    let span = tracing::Span::current();
    span.record("account_id", tracing::field::display(account.id));
    if let Some(profile) = &account.profile_id {
        span.record("profile", profile.as_str());
    }
}

/// Milliseconds, to 0.1 ms, for `duration_ms` / `latency_ms` fields.
pub fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 10_000.0).round() / 10.0
}

/// One tick of a background loop: runs it in a debug `tick` span named after the loop, then logs
/// how long it took (debug).
pub async fn tick<T>(job: &'static str, work: impl Future<Output = T>) -> T {
    let span = tracing::debug_span!("tick", job);
    let started = Instant::now();
    let out = work.instrument(span.clone()).await;
    span.in_scope(|| tracing::debug!(duration_ms = ms(started.elapsed()), "tick done"));
    out
}

/// Lets a repeated log line through at most once per `every`; the next one carries how many were
/// held back meanwhile. For lines a client can trigger in a loop (e.g. the MCP switch's 503).
pub struct Throttle {
    every: Duration,
    state: Mutex<(Option<Instant>, u64)>, // last logged, suppressed since
}

impl Throttle {
    pub const fn new(every: Duration) -> Self {
        Self {
            every,
            state: Mutex::new((None, 0)),
        }
    }

    /// `Some(suppressed since the last one)` when this one may be logged.
    pub fn allow(&self) -> Option<u64> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let now = Instant::now();
        match state.0 {
            Some(last) if now.duration_since(last) < self.every => {
                state.1 += 1;
                None
            }
            _ => {
                let suppressed = state.1;
                *state = (Some(now), 0);
                Some(suppressed)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttle_lets_one_through_per_window_and_counts_the_rest() {
        let t = Throttle::new(Duration::from_secs(3600));
        assert_eq!(t.allow(), Some(0));
        assert_eq!(t.allow(), None);
        assert_eq!(t.allow(), None);
        let t = Throttle::new(Duration::ZERO);
        assert_eq!(t.allow(), Some(0));
        assert_eq!(t.allow(), Some(0));
    }

    #[test]
    fn ms_rounds_to_a_tenth() {
        assert_eq!(ms(Duration::from_micros(1234)), 1.2);
        assert_eq!(ms(Duration::from_secs(2)), 2000.0);
    }
}
