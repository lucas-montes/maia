//! A day's calls to cloud models, and the most each service and each model may
//! make.
//!
//! One [`Budget`] is shared by every model that is not on this machine or the
//! local network. Every call counts, whoever asked for it, against two limits:
//! its **service** (the base URL's host, [`crate::health::host`]: one account
//! at Gemini, OpenRouter or any OpenAI-style server), which has
//! [`DEFAULT_SERVICE_CALLS`] a day unless set otherwise, and its **model**,
//! which has none unless set. A call needs room in both. Once one is reached,
//! that model refuses to be asked until the day ends
//! ([`crate::ModelError::Budget`]). That is not a cool-down: the model is fine,
//! so a chain moves on and never comes back to it as a last resort. Local
//! models are never counted.
//!
//! The day is whatever [`Budget::new`]'s `today` says (the server's local
//! date), and the counts are kept by a [`CallLedger`] so a restart remembers
//! them.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Calls a day for a service whose limit was never set.
pub const DEFAULT_SERVICE_CALLS: u32 = 20;

/// Where the day's calls are kept between runs.
pub trait CallLedger: Send + Sync {
    /// Every model's calls on [day]: `(model id, service, calls)`.
    fn load(&self, day: &str) -> Vec<(String, String, u32)>;
    /// One more call to [model_id] of [service] on [day].
    fn add(&self, day: &str, model_id: &str, service: &str);
}

/// The most calls a day. A service without an entry has `default_service`
/// ([`DEFAULT_SERVICE_CALLS`] unless built otherwise); an entry of `None` is no
/// limit. A model without an entry has no limit of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub default_service: Option<u32>,
    pub services: BTreeMap<String, Option<u32>>,
    pub models: BTreeMap<String, u32>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            default_service: Some(DEFAULT_SERVICE_CALLS),
            services: BTreeMap::new(),
            models: BTreeMap::new(),
        }
    }
}

impl Limits {
    /// [service]'s calls a day; `None`: no limit.
    pub fn service(&self, service: &str) -> Option<u32> {
        self.services
            .get(service)
            .copied()
            .unwrap_or(self.default_service)
    }

    /// [model_id]'s own calls a day; `None`: only its service's limit.
    pub fn model(&self, model_id: &str) -> Option<u32> {
        self.models.get(model_id).copied()
    }
}

/// Which limit refused a call, for [`crate::ModelError::Budget`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spent {
    Service { service: String, limit: u32 },
    Model { model: String, limit: u32 },
}

impl std::fmt::Display for Spent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Spent::Service { service, limit } => write!(f, "{service}: {limit} calls a day"),
            Spent::Model { model, limit } => write!(f, "{model}: {limit} calls a day"),
        }
    }
}

/// One day's calls, by model and by service.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts {
    pub day: String,
    pub models: BTreeMap<String, u32>,
    pub services: BTreeMap<String, u32>,
}

impl Counts {
    pub fn total(&self) -> u32 {
        self.services.values().sum()
    }
}

/// The day's cloud calls and their limits, shared by every cloud model.
pub struct Budget {
    limits: Mutex<Limits>,
    counts: Mutex<Option<Counts>>,
    today: Box<dyn Fn() -> String + Send + Sync>,
    ledger: Option<Arc<dyn CallLedger>>,
}

impl std::fmt::Debug for Budget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Budget")
            .field("limits", &self.limits())
            .field("counts", &self.counts())
            .finish()
    }
}

impl Budget {
    /// [limits], the day named by [today].
    pub fn new(
        limits: Limits,
        today: impl Fn() -> String + Send + Sync + 'static,
        ledger: Option<Arc<dyn CallLedger>>,
    ) -> Self {
        Self {
            limits: Mutex::new(limits),
            counts: Mutex::new(None),
            today: Box::new(today),
            ledger,
        }
    }

    /// No limit anywhere, counted in memory: for tests and tools.
    pub fn unlimited() -> Self {
        let limits = Limits {
            default_service: None,
            ..Limits::default()
        };
        Self::new(limits, || String::from("today"), None)
    }

    pub fn set_limits(&self, limits: Limits) {
        *self.limits.lock().unwrap_or_else(|e| e.into_inner()) = limits;
    }

    pub fn limits(&self) -> Limits {
        self.limits
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// The counts for today, read from the ledger when the day changed.
    fn today_counts<'a>(&self, counts: &'a mut Option<Counts>) -> &'a mut Counts {
        let day = (self.today)();
        if counts.as_ref().is_none_or(|c| c.day != day) {
            let mut fresh = Counts {
                day: day.clone(),
                ..Counts::default()
            };
            let saved = self.ledger.as_ref().map_or_else(Vec::new, |l| l.load(&day));
            for (model, service, calls) in saved {
                *fresh.models.entry(model).or_default() += calls;
                *fresh.services.entry(service).or_default() += calls;
            }
            *counts = Some(fresh);
        }
        counts.as_mut().expect("set just above")
    }

    /// Which limit a call to [model_id] of [service] would go past, if any.
    fn spent(limits: &Limits, counts: &Counts, model_id: &str, service: &str) -> Option<Spent> {
        let used = |map: &BTreeMap<String, u32>, key: &str| map.get(key).copied().unwrap_or(0);
        if let Some(limit) = limits.service(service)
            && used(&counts.services, service) >= limit
        {
            return Some(Spent::Service {
                service: service.to_string(),
                limit,
            });
        }
        if let Some(limit) = limits.model(model_id)
            && used(&counts.models, model_id) >= limit
        {
            return Some(Spent::Model {
                model: model_id.to_string(),
                limit,
            });
        }
        None
    }

    /// Counts one call to [model_id] of [service], or says which limit was
    /// reached; the call must then not be made.
    pub fn try_take(&self, model_id: &str, service: &str) -> Result<(), Spent> {
        let limits = self.limits();
        let mut guard = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        let counts = self.today_counts(&mut guard);
        if let Some(spent) = Self::spent(&limits, counts, model_id, service) {
            return Err(spent);
        }
        *counts.models.entry(model_id.to_string()).or_default() += 1;
        *counts.services.entry(service.to_string()).or_default() += 1;
        if let Some(ledger) = &self.ledger {
            ledger.add(&counts.day, model_id, service);
        }
        Ok(())
    }

    /// Whether [model_id] of [service] may still be asked today.
    pub fn can_take(&self, model_id: &str, service: &str) -> bool {
        let limits = self.limits();
        let mut guard = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        let counts = self.today_counts(&mut guard);
        Self::spent(&limits, counts, model_id, service).is_none()
    }

    /// Today's calls.
    pub fn counts(&self) -> Counts {
        let mut guard = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        self.today_counts(&mut guard).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Memory(Mutex<Vec<(String, String, String)>>);

    impl CallLedger for Memory {
        fn load(&self, day: &str) -> Vec<(String, String, u32)> {
            let mut out: BTreeMap<(String, String), u32> = BTreeMap::new();
            for (d, m, s) in self.0.lock().unwrap().iter() {
                if d == day {
                    *out.entry((m.clone(), s.clone())).or_default() += 1;
                }
            }
            out.into_iter().map(|((m, s), n)| (m, s, n)).collect()
        }
        fn add(&self, day: &str, model_id: &str, service: &str) {
            self.0
                .lock()
                .unwrap()
                .push((day.into(), model_id.into(), service.into()));
        }
    }

    fn limits(services: &[(&str, Option<u32>)], models: &[(&str, u32)]) -> Limits {
        Limits {
            services: services.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
            models: models.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
            ..Limits::default()
        }
    }

    #[test]
    fn a_service_has_20_calls_a_day_unless_set() {
        let budget = Budget::new(Limits::default(), || "d".into(), None);
        for _ in 0..20 {
            assert!(budget.try_take("flash", "gemini").is_ok());
        }
        assert_eq!(
            budget.try_take("pro", "gemini"),
            Err(Spent::Service {
                service: "gemini".into(),
                limit: 20
            }),
            "the service's models share its limit"
        );
        assert!(
            budget.try_take("free", "openrouter").is_ok(),
            "another service has its own"
        );
    }

    #[test]
    fn a_call_needs_room_in_its_service_and_its_model() {
        let budget = Budget::new(
            limits(
                &[("openrouter", Some(3)), ("gemini", None)],
                &[("flash", 1)],
            ),
            || "d".into(),
            None,
        );
        assert!(budget.try_take("flash", "gemini").is_ok());
        assert_eq!(
            budget.try_take("flash", "gemini"),
            Err(Spent::Model {
                model: "flash".into(),
                limit: 1
            })
        );
        assert!(!budget.can_take("flash", "gemini"));
        for _ in 0..50 {
            assert!(
                budget.try_take("pro", "gemini").is_ok(),
                "no limit on the service"
            );
        }
        for _ in 0..3 {
            assert!(budget.try_take("a", "openrouter").is_ok());
        }
        assert!(budget.try_take("b", "openrouter").is_err());
        assert_eq!(budget.counts().total(), 54);
    }

    #[test]
    fn a_restart_reads_the_days_counts_and_a_new_day_starts_again() {
        let day = Arc::new(Mutex::new(String::from("2026-12-18")));
        let ledger = Arc::new(Memory::default());
        let l = limits(&[("openrouter", Some(2))], &[]);
        let clock = day.clone();
        let first = Budget::new(
            l.clone(),
            move || clock.lock().unwrap().clone(),
            Some(ledger.clone()),
        );
        assert!(first.try_take("a", "openrouter").is_ok());
        let clock = day.clone();
        let again = Budget::new(
            l,
            move || clock.lock().unwrap().clone(),
            Some(ledger.clone()),
        );
        assert_eq!(again.counts().services["openrouter"], 1);
        assert!(again.try_take("b", "openrouter").is_ok());
        assert!(again.try_take("b", "openrouter").is_err());

        *day.lock().unwrap() = "2026-12-19".into();
        assert!(again.can_take("a", "openrouter"));
        assert!(again.try_take("a", "openrouter").is_ok());
        assert_eq!(ledger.0.lock().unwrap().len(), 3);
    }

    #[test]
    fn unlimited_counts_but_never_refuses() {
        let budget = Budget::unlimited();
        for _ in 0..100 {
            assert!(budget.try_take("a", "gemini").is_ok());
        }
        assert_eq!(budget.counts().total(), 100);
    }
}
