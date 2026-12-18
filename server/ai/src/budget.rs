//! A day's calls to cloud models, and the most that may be made.
//!
//! One [`Budget`] is shared by every model that is not on this machine or the
//! local network: every call any of them makes counts, whoever asked for it.
//! Once the day's limit is reached, those models refuse to be asked until the
//! day ends ([`crate::ModelError::Budget`]). That is not a cool-down: the model
//! is fine, so a chain moves on and never comes back to it as a last resort.
//! Local models are never counted.
//!
//! The day is whatever [`Budget::new`]'s `today` says (the server's local
//! date), and the counts are kept by a [`CallLedger`] so a restart remembers
//! them.

use std::sync::{Arc, Mutex};

/// Where the day's calls are kept between runs.
pub trait CallLedger: Send + Sync {
    /// Every call counted on [day] so far, all models together.
    fn load(&self, day: &str) -> u32;
    /// One more call to [model_id] on [day].
    fn add(&self, day: &str, model_id: &str);
}

/// What [Budget::status] reports.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetStatus {
    pub day: String,
    pub used: u32,
    /// `None`: no limit.
    pub limit: Option<u32>,
}

struct Count {
    day: String,
    used: u32,
}

/// The day's cloud calls and their limit, shared by every cloud model.
pub struct Budget {
    limit: Mutex<Option<u32>>,
    count: Mutex<Option<Count>>,
    today: Box<dyn Fn() -> String + Send + Sync>,
    ledger: Option<Arc<dyn CallLedger>>,
}

impl std::fmt::Debug for Budget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Budget")
            .field("status", &self.status())
            .finish()
    }
}

impl Budget {
    /// [limit] calls a day (`None`: no limit), the day named by [today].
    pub fn new(
        limit: Option<u32>,
        today: impl Fn() -> String + Send + Sync + 'static,
        ledger: Option<Arc<dyn CallLedger>>,
    ) -> Self {
        Self {
            limit: Mutex::new(limit),
            count: Mutex::new(None),
            today: Box::new(today),
            ledger,
        }
    }

    /// No limit, counted in memory: for tests and tools.
    pub fn unlimited() -> Self {
        Self::new(None, || String::from("today"), None)
    }

    pub fn set_limit(&self, limit: Option<u32>) {
        *self.limit.lock().unwrap_or_else(|e| e.into_inner()) = limit;
    }

    pub fn limit(&self) -> Option<u32> {
        *self.limit.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The count for today, read from the ledger when the day changed.
    fn today_count<'a>(&self, count: &'a mut Option<Count>) -> &'a mut Count {
        let day = (self.today)();
        if count.as_ref().is_none_or(|c| c.day != day) {
            let used = self.ledger.as_ref().map_or(0, |l| l.load(&day));
            *count = Some(Count { day, used });
        }
        count.as_mut().expect("set just above")
    }

    /// Counts one call to [model_id], or `false` when the day's limit is
    /// reached and the call must not be made.
    pub fn try_take(&self, model_id: &str) -> bool {
        let limit = self.limit();
        let mut guard = self.count.lock().unwrap_or_else(|e| e.into_inner());
        let count = self.today_count(&mut guard);
        if limit.is_some_and(|l| count.used >= l) {
            return false;
        }
        count.used += 1;
        if let Some(ledger) = &self.ledger {
            ledger.add(&count.day, model_id);
        }
        true
    }

    /// Whether no cloud call may be made for the rest of the day.
    pub fn exhausted(&self) -> bool {
        self.limit().is_some_and(|l| self.status().used >= l)
    }

    pub fn status(&self) -> BudgetStatus {
        let limit = self.limit();
        let mut guard = self.count.lock().unwrap_or_else(|e| e.into_inner());
        let count = self.today_count(&mut guard);
        BudgetStatus {
            day: count.day.clone(),
            used: count.used,
            limit,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Memory(Mutex<Vec<(String, String)>>);

    impl CallLedger for Memory {
        fn load(&self, day: &str) -> u32 {
            self.0
                .lock()
                .unwrap()
                .iter()
                .filter(|(d, _)| d == day)
                .count() as u32
        }
        fn add(&self, day: &str, model_id: &str) {
            self.0.lock().unwrap().push((day.into(), model_id.into()));
        }
    }

    #[test]
    fn the_limit_stops_calls_and_a_new_day_starts_again() {
        let day = Arc::new(Mutex::new(String::from("2026-12-18")));
        let ledger = Arc::new(Memory::default());
        let clock = day.clone();
        let budget = Budget::new(
            Some(2),
            move || clock.lock().unwrap().clone(),
            Some(ledger.clone()),
        );
        assert!(budget.try_take("a"));
        assert!(budget.try_take("b"));
        assert!(!budget.try_take("a"));
        assert!(budget.exhausted());
        assert_eq!(budget.status().used, 2);

        *day.lock().unwrap() = "2026-12-19".into();
        assert!(!budget.exhausted());
        assert!(budget.try_take("a"));
        assert_eq!(ledger.0.lock().unwrap().len(), 3);
    }

    #[test]
    fn a_restart_reads_the_days_count_from_the_ledger() {
        let ledger = Arc::new(Memory::default());
        let first = Budget::new(Some(3), || "d".into(), Some(ledger.clone()));
        assert!(first.try_take("a"));
        assert!(first.try_take("a"));
        let again = Budget::new(Some(3), || "d".into(), Some(ledger));
        assert_eq!(again.status().used, 2);
        assert!(again.try_take("a"));
        assert!(!again.try_take("a"));
    }

    #[test]
    fn no_limit_counts_but_never_refuses() {
        let budget = Budget::unlimited();
        for _ in 0..100 {
            assert!(budget.try_take("a"));
        }
        assert_eq!(budget.status().used, 100);
        budget.set_limit(Some(100));
        assert!(!budget.try_take("a"));
    }
}
