//! Whether a model is worth asking now, and how many calls it takes at once.
//!
//! A model that failed in a way that will repeat (a used-up quota, a refused
//! key, a server that is down) cools down: chains skip it until the time is
//! up, and ask it only as a last resort, after every other model failed. The
//! state is kept by a [`HealthStore`] so a restart remembers it.
//!
//! Failures about one input (an empty answer, bad JSON, a schema mismatch, a
//! `400`) do not cool a model down: they prove it is reachable.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::time::Instant;

use serde::Serialize;

use crate::http::Limit;
use crate::reply::Failure;

/// How long a used-up quota cools a model down. Providers do not say when a
/// quota resets, so it is asked again now and then.
pub const QUOTA_REST: Duration = Duration::from_secs(60 * 60);
/// The longest a rate limit cools a model down.
pub const MAX_LIMIT_REST: Duration = Duration::from_secs(60 * 60);
/// The first cool-down after a model could not be reached; it doubles with
/// each failure in a row.
pub const FIRST_BACKOFF: Duration = Duration::from_secs(30);
/// The longest cool-down after a model could not be reached.
pub const MAX_BACKOFF: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Ok,
    /// Skipped until `cooling_until`.
    Cooling,
    /// Its key was refused; skipped until the key changes.
    Disabled,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Ok => "ok",
            State::Cooling => "cooling",
            State::Disabled => "disabled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ok" => Some(State::Ok),
            "cooling" => Some(State::Cooling),
            "disabled" => Some(State::Disabled),
            _ => None,
        }
    }
}

/// One model's health, as stored. Times are epoch milliseconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthRecord {
    pub model_id: String,
    pub state: State,
    /// The failure that set the state; `None` when `ok`.
    pub failure: Option<String>,
    pub last_error: Option<String>,
    /// Failures in a row that cooled it down; a reply of any kind resets it.
    pub consecutive: u32,
    pub cooling_until: Option<i64>,
    /// Fingerprint of the key that was refused, when `disabled`.
    pub key_hash: Option<String>,
    pub updated_at: i64,
}

impl HealthRecord {
    pub fn ok(model_id: &str, now: i64) -> Self {
        Self {
            model_id: model_id.to_string(),
            state: State::Ok,
            failure: None,
            last_error: None,
            consecutive: 0,
            cooling_until: None,
            key_hash: None,
            updated_at: now,
        }
    }
}

/// Where health records are kept between runs.
pub trait HealthStore: Send + Sync {
    fn save(&self, record: &HealthRecord);
}

/// A failure that should keep a model from being asked for a while.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// The day's quota or the credit is used up.
    Exhausted,
    /// A rate limit too long to wait out, with its length.
    LongLimit(Duration),
    /// The key was refused (`401`, `403`).
    Refused,
    /// No answer: the server is down, a `5xx`, a timeout, a wrong URL.
    Unreachable,
}

/// What a call's outcome says about the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It answered, usable or not: it is fine.
    Reachable,
    Trouble(Trouble),
    /// Says nothing either way (a local I/O error, a short rate limit).
    Unknown,
}

/// The verdict on a failed call. [`status`] is the HTTP status when the
/// provider answered; `None` when no answer came.
pub fn verdict(
    failure: Failure,
    status: Option<u16>,
    limit: Option<Limit>,
    max_wait: Duration,
) -> Verdict {
    match (limit, failure) {
        (Some(Limit::Exhausted), _) => Verdict::Trouble(Trouble::Exhausted),
        (Some(Limit::Busy(Some(wait))), _) if wait > max_wait.max(Duration::from_secs(60)) => {
            Verdict::Trouble(Trouble::LongLimit(wait.min(MAX_LIMIT_REST)))
        }
        (Some(Limit::Busy(_)), _) => Verdict::Unknown,
        (None, Failure::Timeout | Failure::Network) => Verdict::Trouble(Trouble::Unreachable),
        (None, Failure::Api) => match status {
            Some(401 | 403) => Verdict::Trouble(Trouble::Refused),
            Some(404 | 408) => Verdict::Trouble(Trouble::Unreachable),
            Some(s) if s >= 500 => Verdict::Trouble(Trouble::Unreachable),
            _ => Verdict::Reachable,
        },
        _ => Verdict::Reachable,
    }
}

/// The record after a failure that cools the model down.
pub fn after_trouble(
    record: &HealthRecord,
    trouble: Trouble,
    failure: Failure,
    error: &str,
    key_hash: &str,
    now: i64,
) -> HealthRecord {
    let consecutive = record.consecutive.saturating_add(1);
    let until = |rest: Duration| Some(now + rest.as_millis() as i64);
    let (state, cooling_until, key_hash) = match trouble {
        Trouble::Exhausted => (State::Cooling, until(QUOTA_REST), None),
        Trouble::LongLimit(wait) => (State::Cooling, until(wait), None),
        Trouble::Refused => (State::Disabled, None, Some(key_hash.to_string())),
        Trouble::Unreachable => (State::Cooling, until(backoff(consecutive)), None),
    };
    HealthRecord {
        model_id: record.model_id.clone(),
        state,
        failure: Some(failure.as_str().to_string()),
        last_error: Some(error.to_string()),
        consecutive,
        cooling_until,
        key_hash,
        updated_at: now,
    }
}

/// 30 s, 1 min, 2 min, … at most 30 min.
pub fn backoff(consecutive: u32) -> Duration {
    let doublings = consecutive.saturating_sub(1).min(16);
    (FIRST_BACKOFF * 2u32.pow(doublings)).min(MAX_BACKOFF)
}

/// Whether a chain asks the model in its turn, or keeps it for the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Availability {
    Ready,
    /// Cooling down until then (epoch ms).
    Cooling(i64),
    Disabled,
}

pub fn availability(record: &HealthRecord, now: i64) -> Availability {
    match record.state {
        State::Ok => Availability::Ready,
        State::Cooling => match record.cooling_until {
            Some(until) if until > now => Availability::Cooling(until),
            _ => Availability::Ready,
        },
        State::Disabled => Availability::Disabled,
    }
}

/// A stored record as it applies to this run: a key that changed since it
/// was refused is given another chance.
pub fn restored(record: HealthRecord, key_hash: &str, now: i64) -> HealthRecord {
    if record.state == State::Disabled && record.key_hash.as_deref() != Some(key_hash) {
        return HealthRecord::ok(&record.model_id, now);
    }
    record
}

/// FNV-1a: a stable fingerprint of a key, so the store never holds the key.
pub fn key_hash(key: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.trim().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// A base URL's host, lowercase, without user, port or brackets: the
/// service a cloud model's daily limit is counted by
/// ([`crate::Budget`]).
pub fn host(base_url: &str) -> String {
    let rest = base_url
        .split_once("://")
        .map_or(base_url, |(_, rest)| rest);
    let authority = rest.split('/').next().unwrap_or_default();
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if let Some(bracketed) = authority.strip_prefix('[') {
        bracketed.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    }
    .to_ascii_lowercase()
}

/// Whether a base URL points at this machine or the local network, where a
/// model shares one GPU and takes one call at a time.
pub fn is_local(base_url: &str) -> bool {
    let host = host(base_url);
    if host == "localhost"
        || [".local", ".lan", ".internal", ".home.arpa"]
            .iter()
            .any(|s| host.ends_with(s))
    {
        return true;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Ok(std::net::IpAddr::V6(ip)) => {
            ip.is_loopback()
                || (ip.segments()[0] & 0xfe00) == 0xfc00
                || (ip.segments()[0] & 0xffc0) == 0xfe80
        }
        Err(_) => false,
    }
}

/// At most [`limit`] calls started in any 60 seconds.
#[derive(Debug)]
pub struct RateWindow {
    limit: usize,
    started: Mutex<VecDeque<Instant>>,
}

impl RateWindow {
    pub fn new(limit: u32) -> Self {
        Self {
            limit: limit.max(1) as usize,
            started: Mutex::new(VecDeque::new()),
        }
    }

    /// Waits until a call may start, and counts it.
    pub async fn take(&self) {
        const WINDOW: Duration = Duration::from_secs(60);
        loop {
            let wait = {
                let mut started = self
                    .started
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                while started.front().is_some_and(|t| t.elapsed() >= WINDOW) {
                    started.pop_front();
                }
                if started.len() < self.limit {
                    started.push_back(Instant::now());
                    return;
                }
                WINDOW.saturating_sub(started.front().map(Instant::elapsed).unwrap_or_default())
            };
            tokio::time::sleep(wait.max(Duration::from_millis(10))).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    fn record() -> HealthRecord {
        HealthRecord::ok("m", 0)
    }

    #[test]
    fn each_failure_gets_its_verdict() {
        let v = |failure, status, limit| verdict(failure, status, limit, MIN);
        assert_eq!(
            v(Failure::QuotaExhausted, Some(429), Some(Limit::Exhausted)),
            Verdict::Trouble(Trouble::Exhausted)
        );
        assert_eq!(
            v(
                Failure::RateLimited,
                Some(429),
                Some(Limit::Busy(Some(Duration::from_secs(20))))
            ),
            Verdict::Unknown,
            "a short limit is waited out, not cooled"
        );
        assert_eq!(
            v(Failure::RateLimited, Some(429), Some(Limit::Busy(None))),
            Verdict::Unknown
        );
        assert_eq!(
            v(
                Failure::RateLimited,
                Some(429),
                Some(Limit::Busy(Some(Duration::from_secs(600))))
            ),
            Verdict::Trouble(Trouble::LongLimit(Duration::from_secs(600)))
        );
        assert_eq!(
            v(
                Failure::RateLimited,
                Some(429),
                Some(Limit::Busy(Some(Duration::from_secs(86_400))))
            ),
            Verdict::Trouble(Trouble::LongLimit(MAX_LIMIT_REST))
        );
        assert_eq!(
            v(Failure::Api, Some(401), None),
            Verdict::Trouble(Trouble::Refused)
        );
        assert_eq!(
            v(Failure::Api, Some(403), None),
            Verdict::Trouble(Trouble::Refused)
        );
        assert_eq!(
            v(Failure::Api, Some(502), None),
            Verdict::Trouble(Trouble::Unreachable)
        );
        assert_eq!(
            v(Failure::Api, Some(404), None),
            Verdict::Trouble(Trouble::Unreachable)
        );
        assert_eq!(
            v(Failure::Timeout, None, None),
            Verdict::Trouble(Trouble::Unreachable)
        );
        assert_eq!(
            v(Failure::Network, None, None),
            Verdict::Trouble(Trouble::Unreachable)
        );
        assert_eq!(
            v(Failure::Api, Some(400), None),
            Verdict::Reachable,
            "a bad request is about the input"
        );
        for answer in [
            Failure::Empty,
            Failure::Incomplete,
            Failure::BadJson,
            Failure::SchemaMismatch,
        ] {
            assert_eq!(v(answer, None, None), Verdict::Reachable, "{answer:?}");
        }
    }

    #[test]
    fn an_unreachable_model_backs_off_longer_each_time() {
        assert_eq!(backoff(1), Duration::from_secs(30));
        assert_eq!(backoff(2), Duration::from_secs(60));
        assert_eq!(backoff(3), Duration::from_secs(120));
        assert_eq!(backoff(7), MAX_BACKOFF);
        assert_eq!(backoff(100), MAX_BACKOFF);

        let once = after_trouble(
            &record(),
            Trouble::Unreachable,
            Failure::Timeout,
            "slow",
            "k",
            1_000,
        );
        assert_eq!(
            (once.state, once.consecutive, once.cooling_until),
            (State::Cooling, 1, Some(31_000))
        );
        let twice = after_trouble(
            &once,
            Trouble::Unreachable,
            Failure::Network,
            "down",
            "k",
            40_000,
        );
        assert_eq!((twice.consecutive, twice.cooling_until), (2, Some(100_000)));
        assert_eq!(twice.failure.as_deref(), Some("network_error"));
        assert_eq!(twice.last_error.as_deref(), Some("down"));
    }

    #[test]
    fn a_quota_and_a_long_limit_cool_for_their_time() {
        let quota = after_trouble(
            &record(),
            Trouble::Exhausted,
            Failure::QuotaExhausted,
            "q",
            "k",
            0,
        );
        assert_eq!(quota.cooling_until, Some(QUOTA_REST.as_millis() as i64));
        let limit = after_trouble(
            &record(),
            Trouble::LongLimit(Duration::from_secs(90)),
            Failure::RateLimited,
            "l",
            "k",
            0,
        );
        assert_eq!(limit.cooling_until, Some(90_000));
    }

    #[test]
    fn a_refused_key_stays_off_until_it_changes() {
        let off = after_trouble(
            &record(),
            Trouble::Refused,
            Failure::Api,
            "401: bad key",
            "old",
            5,
        );
        assert_eq!((off.state, off.cooling_until), (State::Disabled, None));
        assert_eq!(
            availability(&off, i64::MAX),
            Availability::Disabled,
            "time alone does not bring it back"
        );
        assert_eq!(restored(off.clone(), "old", 9).state, State::Disabled);
        let back = restored(off, "new", 9);
        assert_eq!((back.state, back.updated_at), (State::Ok, 9));
    }

    #[test]
    fn a_cool_down_ends_on_time() {
        let cooling = after_trouble(
            &record(),
            Trouble::Unreachable,
            Failure::Timeout,
            "t",
            "k",
            0,
        );
        assert_eq!(
            availability(&cooling, 29_999),
            Availability::Cooling(30_000)
        );
        assert_eq!(availability(&cooling, 30_000), Availability::Ready);
        assert!(Availability::Ready < Availability::Cooling(0));
        assert!(Availability::Cooling(i64::MAX) < Availability::Disabled);
    }

    #[test]
    fn local_endpoints_are_recognised() {
        for url in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:8080",
            "http://[::1]:11434/v1",
            "http://192.168.1.20:11434/v1",
            "http://10.0.0.5/v1",
            "http://gpu-box.lan:11434",
            "http://desk.local/v1",
        ] {
            assert!(is_local(url), "{url}");
        }
        for url in [
            "https://api.openai.com/v1",
            "https://openrouter.ai/api/v1",
            "https://generativelanguage.googleapis.com/v1beta",
            "http://8.8.8.8/v1",
        ] {
            assert!(!is_local(url), "{url}");
        }
    }

    #[test]
    fn a_key_fingerprint_is_stable_and_hides_the_key() {
        assert_eq!(key_hash("secret"), key_hash(" secret "));
        assert_ne!(key_hash("secret"), key_hash("other"));
        assert!(!key_hash("secret").contains("secret"));
        assert_eq!(key_hash("").len(), 16);
    }

    #[tokio::test(start_paused = true)]
    async fn a_rate_window_holds_the_call_over_the_limit() {
        let window = RateWindow::new(2);
        let started = tokio::time::Instant::now();
        window.take().await;
        window.take().await;
        assert!(started.elapsed() < Duration::from_secs(1));
        window.take().await;
        assert!(
            started.elapsed() >= Duration::from_secs(59),
            "{:?}",
            started.elapsed()
        );
    }
}
