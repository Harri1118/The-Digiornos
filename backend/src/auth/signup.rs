//! Signup protection (tasks/todo.md #4): a per-IP throttle on registrations and logins, and the
//! challenge a human answers to register. Account code, kept with auth so it moves with the
//! accounts (tasks/db-split-plan.md). The numbers are in limits.rs.
//!
//! ## The challenge
//! `GET /auth/challenge` → `{ token, question, expires_at }`: a small sum ("What is 7 plus 12?").
//! The server keeps nothing for it: the token is `<id>.<expires>.<mac>`, where the mac is
//! HMAC-SHA256(secret, "<id>.<expires>.<answer>"), so the answer isn't in the token and only the
//! right answer reproduces the mac. `POST /auth/register` sends `{ challenge_token, answer }`.
//! A token is good for one try within CHALLENGE_TTL: any attempt with it (right or wrong) uses it
//! up (ids are remembered until they expire), so a wrong answer means a new challenge.
//! The secret is CHALLENGE_SECRET, or random per start: a restart then invalidates outstanding
//! challenges (the form just asks for a new one).
//!
//! ## Agents
//! `register_agent` (MCP) has no challenge, and its own per-IP limit (SIGNUP_AGENT). Any agent is
//! an LLM that would solve the sum in one call, so a challenge would only cost every agent a
//! round trip (and break clients that call register_agent directly) without stopping one. What
//! bounds agent accounts: the admin's MCP switch, the per-IP limit, one game per agent
//! (limits::AGENT_GAMES), and agent accounts being deleted with their game.
//!
//! ## Guests
//! `POST /auth/guest` ("Play now", auth/guests.rs) has no challenge either, on purpose: it is the
//! one-click way in, and a question first would undo the click. A guest can do less than any
//! registered account (one game at a time, no login, no MCP, no admin), lives only until it has
//! no game and has been idle for GUEST_IDLE_HOURS, and has its own per-IP limit (SIGNUP_GUEST).
//! A script farming guests gets one capped game each, 10 an hour per address: the same cost a
//! person clicking Play now ten times would cause.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::Instant;

use chrono::{DateTime, Utc};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::error::{ApiError, ApiResult};
use crate::limits::{self, Limiter, too_many};

type HmacSha256 = Hmac<Sha256>;

/// What `GET /auth/challenge` returns.
#[derive(Debug, Serialize, Deserialize)]
pub struct Challenge {
    pub token: String,
    pub question: String,
    pub expires_at: DateTime<Utc>,
}

pub struct Signups {
    /// Whether registering needs a solved challenge (off only in tests about something else).
    required: bool,
    secret: Vec<u8>,
    /// Challenge ids already tried → when they expire (unix seconds).
    used: Mutex<HashMap<String, i64>>,
    /// None: no throttle (RATE_LIMIT_SCALE=0, tests).
    throttle: Option<Throttle>,
}

struct Throttle {
    human: Limiter<IpAddr>,
    agent: Limiter<IpAddr>,
    guest: Limiter<IpAddr>,
    login: Limiter<IpAddr>,
}

pub const NO_CHALLENGE: &str = "Registering needs the answer to a challenge: GET /auth/challenge, then send challenge_token and answer.";
pub const CHALLENGE_EXPIRED: &str = "That challenge has expired: get a new one.";
pub const CHALLENGE_USED: &str = "That challenge was already used: get a new one.";
pub const WRONG_ANSWER: &str = "Wrong answer to the challenge: try a new one.";

impl Signups {
    /// The challenge is required; the throttle follows `scale` (limits.rs, RATE_LIMIT_SCALE).
    pub fn new(secret: Vec<u8>, scale: f64) -> Self {
        let throttle = (scale > 0.0).then(|| Throttle {
            human: Limiter::new(limits::SIGNUP_HUMAN.scaled(scale)),
            agent: Limiter::new(limits::SIGNUP_AGENT.scaled(scale)),
            guest: Limiter::new(limits::SIGNUP_GUEST.scaled(scale)),
            login: Limiter::new(limits::LOGIN.scaled(scale)),
        });
        Self {
            required: true,
            secret,
            used: Mutex::new(HashMap::new()),
            throttle,
        }
    }

    /// CHALLENGE_SECRET, or a random secret for this run.
    pub fn from_env(scale: f64) -> Self {
        let secret = match std::env::var("CHALLENGE_SECRET") {
            Ok(s) if !s.trim().is_empty() => s.into_bytes(),
            _ => {
                tracing::info!(
                    "CHALLENGE_SECRET is unset: using a random one (a restart invalidates open registration challenges)"
                );
                rand::random::<[u8; 32]>().to_vec()
            }
        };
        Self::new(secret, scale)
    }

    /// No challenge, no throttle.
    #[cfg(test)]
    pub fn off() -> Self {
        Self {
            required: false,
            ..Self::new(Vec::new(), 0.0)
        }
    }

    fn mac(&self, id: &str, expires: i64, answer: &str) -> HmacSha256 {
        let mut mac = HmacSha256::new_from_slice(&self.secret).expect("HMAC takes any key");
        mac.update(format!("{id}.{expires}.{answer}").as_bytes());
        mac
    }

    /// A new challenge, valid until `now` + CHALLENGE_TTL.
    pub fn challenge(&self, now: DateTime<Utc>) -> Challenge {
        let (question, answer) = puzzle();
        let id: String = rand::random::<[u8; 12]>()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let expires_at =
            now + chrono::Duration::from_std(limits::CHALLENGE_TTL).expect("a short duration");
        let expires = expires_at.timestamp();
        let mac: String = self
            .mac(&id, expires, &answer.to_string())
            .finalize()
            .into_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Challenge {
            token: format!("{id}.{expires}.{mac}"),
            question,
            expires_at,
        }
    }

    /// Checks a registration's answer (and uses the token up). Ok without one if not required.
    pub fn check(
        &self,
        token: Option<&str>,
        answer: Option<&str>,
        now: DateTime<Utc>,
    ) -> ApiResult<()> {
        if !self.required {
            return Ok(());
        }
        let (Some(token), Some(answer)) = (token, answer) else {
            return Err(ApiError::bad_request(NO_CHALLENGE));
        };
        let mut parts = token.trim().splitn(3, '.');
        let (Some(id), Some(expires), Some(mac)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(ApiError::bad_request(WRONG_ANSWER));
        };
        let (Ok(expires), Some(mac)) = (expires.parse::<i64>(), from_hex(mac)) else {
            return Err(ApiError::bad_request(WRONG_ANSWER));
        };
        if expires <= now.timestamp() {
            return Err(ApiError::bad_request(CHALLENGE_EXPIRED));
        }
        {
            let mut used = self.used.lock().expect("challenge lock");
            used.retain(|_, exp| *exp > now.timestamp());
            if used.insert(id.to_owned(), expires).is_some() {
                return Err(ApiError::bad_request(CHALLENGE_USED));
            }
        }
        // "12", " 12 ", "+12" all mean 12; anything that isn't a number is wrong.
        let answer = answer.trim().parse::<i64>().map(|n| n.to_string());
        let right =
            answer.is_ok_and(|answer| self.mac(id, expires, &answer).verify_slice(&mac).is_ok());
        if right {
            Ok(())
        } else {
            Err(ApiError::bad_request(WRONG_ANSWER))
        }
    }

    fn take(
        &self,
        which: fn(&Throttle) -> &Limiter<IpAddr>,
        ip: Option<IpAddr>,
        what: &str,
    ) -> ApiResult<()> {
        let (Some(throttle), Some(ip)) = (&self.throttle, ip) else {
            return Ok(());
        };
        which(throttle).take(&ip, Instant::now()).map_err(|wait| {
            tracing::info!(limit = what, "rate limited (signup/login)");
            too_many(what, wait)
        })
    }

    /// One human registration from `ip` (taken once the challenge passed).
    pub fn human_signup(&self, ip: Option<IpAddr>) -> ApiResult<()> {
        self.take(|t| &t.human, ip, "Too many new accounts from your address")
    }

    /// One agent registration (MCP register_agent) from `ip`.
    pub fn agent_signup(&self, ip: Option<IpAddr>) -> ApiResult<()> {
        self.take(|t| &t.agent, ip, "Too many new agents from your address")
    }

    /// One guest account ("Play now", auth/guests.rs) from `ip`.
    pub fn guest_signup(&self, ip: Option<IpAddr>) -> ApiResult<()> {
        self.take(
            |t| &t.guest,
            ip,
            "Too many guest accounts from your address",
        )
    }

    /// One login attempt (REST or MCP) from `ip`.
    pub fn login(&self, ip: Option<IpAddr>) -> ApiResult<()> {
        self.take(
            |t| &t.login,
            ip,
            "Too many login attempts from your address",
        )
    }
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// A small sum and its answer.
fn puzzle() -> (String, i64) {
    match rand::random_range(0..3) {
        0 => {
            let (a, b) = (rand::random_range(2..=20), rand::random_range(2..=20));
            (format!("What is {a} plus {b}?"), a + b)
        }
        1 => {
            let (a, b) = (rand::random_range(10..=30), rand::random_range(1..=9));
            (format!("What is {a} minus {b}?"), a - b)
        }
        _ => {
            let (a, b) = (rand::random_range(2..=9), rand::random_range(2..=9));
            (format!("What is {a} times {b}?"), a * b)
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The answer, worked out from the question (what a person does).
    pub(crate) fn solve(question: &str) -> i64 {
        let words: Vec<&str> = question.trim_end_matches('?').split_whitespace().collect();
        let (a, op, b) = (words[2], words[3], words[4]);
        let (a, b): (i64, i64) = (a.parse().unwrap(), b.parse().unwrap());
        match op {
            "plus" => a + b,
            "minus" => a - b,
            "times" => a * b,
            _ => panic!("unknown question: {question}"),
        }
    }

    fn signups() -> Signups {
        Signups::new(b"test secret".to_vec(), 1.0)
    }

    #[test]
    fn the_right_answer_passes_once() {
        let s = signups();
        let now = Utc::now();
        let c = s.challenge(now);
        let answer = solve(&c.question).to_string();
        assert!(!c.token.contains(&format!(".{answer}.")));
        s.check(Some(&c.token), Some(&format!(" {answer} ")), now)
            .unwrap();
        let again = s.check(Some(&c.token), Some(&answer), now).unwrap_err();
        assert_eq!(again.message, CHALLENGE_USED);
    }

    #[test]
    fn a_wrong_answer_uses_the_challenge_up() {
        let s = signups();
        let now = Utc::now();
        let c = s.challenge(now);
        let answer = solve(&c.question);
        let wrong = s
            .check(Some(&c.token), Some(&(answer + 1).to_string()), now)
            .unwrap_err();
        assert_eq!(wrong.message, WRONG_ANSWER);
        let not_a_number = s.challenge(now);
        let err = s
            .check(Some(&not_a_number.token), Some("twelve"), now)
            .unwrap_err();
        assert_eq!(err.message, WRONG_ANSWER);
        // no second guess with the same token
        let retry = s
            .check(Some(&c.token), Some(&answer.to_string()), now)
            .unwrap_err();
        assert_eq!(retry.message, CHALLENGE_USED);
    }

    #[test]
    fn challenges_expire_and_belong_to_their_server() {
        let s = signups();
        let now = Utc::now();
        let c = s.challenge(now);
        let answer = solve(&c.question).to_string();
        let later = now + chrono::Duration::minutes(10) + chrono::Duration::seconds(1);
        let err = s.check(Some(&c.token), Some(&answer), later).unwrap_err();
        assert_eq!(err.message, CHALLENGE_EXPIRED);
        // another secret (another server, or after a restart) doesn't accept it
        let other = Signups::new(b"another secret".to_vec(), 1.0);
        let c = s.challenge(now);
        let answer = solve(&c.question).to_string();
        let err = other.check(Some(&c.token), Some(&answer), now).unwrap_err();
        assert_eq!(err.message, WRONG_ANSWER);
        // a forged expiry breaks the mac
        let mut parts: Vec<&str> = c.token.split('.').collect();
        let forged_exp = (now.timestamp() + 99_999).to_string();
        parts[1] = &forged_exp;
        let err = s
            .check(Some(&parts.join(".")), Some(&answer), now)
            .unwrap_err();
        assert_eq!(err.message, WRONG_ANSWER);
        // missing, garbage
        assert_eq!(s.check(None, None, now).unwrap_err().message, NO_CHALLENGE);
        assert_eq!(
            s.check(Some("garbage"), Some("1"), now)
                .unwrap_err()
                .message,
            WRONG_ANSWER
        );
    }

    #[test]
    fn off_needs_no_challenge() {
        Signups::off().check(None, None, Utc::now()).unwrap();
    }
}
