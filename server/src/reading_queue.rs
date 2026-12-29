//! Which receipts are being read now, and which wait, in their real order,
//! with the model each one waits for or is being read by.
//!
//! In memory only: it describes jobs of this process. After a restart
//! `resume_unfinished` queues the unfinished receipts again, which fills it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

struct Job {
    key: u64,
    receipt_id: String,
    /// When the current model call started; `None` while waiting.
    started: Option<Instant>,
    /// The model it waits for or is being read by; `None` before its first.
    model: Option<String>,
}

#[derive(Default)]
struct Jobs {
    next_key: u64,
    list: Vec<Job>,
}

#[derive(Clone, Default)]
pub struct ReadingQueue(Arc<Mutex<Jobs>>);

/// A job's place in the queue, given up when dropped, however the job ends.
pub struct Place {
    queue: ReadingQueue,
    key: u64,
}

impl ReadingQueue {
    fn jobs(&self) -> MutexGuard<'_, Jobs> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Joins the end of the queue.
    pub fn join(&self, receipt_id: &str) -> Place {
        self.push(&mut self.jobs(), receipt_id)
    }

    /// Joins the end of the queue unless a job already holds [receipt_id]:
    /// one reader per receipt, whoever asks.
    pub fn claim(&self, receipt_id: &str) -> Option<Place> {
        let mut jobs = self.jobs();
        if jobs.list.iter().any(|j| j.receipt_id == receipt_id) {
            return None;
        }
        Some(self.push(&mut jobs, receipt_id))
    }

    fn push(&self, jobs: &mut Jobs, receipt_id: &str) -> Place {
        let key = jobs.next_key;
        jobs.next_key += 1;
        jobs.list.push(Job {
            key,
            receipt_id: receipt_id.to_string(),
            started: None,
            model: None,
        });
        Place {
            queue: self.clone(),
            key,
        }
    }

    /// The receipts a model is reading, how long for in milliseconds, and
    /// which model.
    pub fn reading(&self) -> Vec<(String, u64, Option<String>)> {
        self.jobs()
            .list
            .iter()
            .filter_map(|j| {
                Some((
                    j.receipt_id.clone(),
                    j.started?.elapsed().as_millis() as u64,
                    j.model.clone(),
                ))
            })
            .collect()
    }

    /// The receipts waiting for a turn, next one first.
    pub fn waiting(&self) -> Vec<String> {
        self.jobs()
            .list
            .iter()
            .filter(|j| j.started.is_none())
            .map(|j| j.receipt_id.clone())
            .collect()
    }

    /// The waiting receipts that wait for a model's slot, and which model.
    pub fn waiting_for(&self) -> Vec<(String, String)> {
        self.jobs()
            .list
            .iter()
            .filter(|j| j.started.is_none())
            .filter_map(|j| Some((j.receipt_id.clone(), j.model.clone()?)))
            .collect()
    }
}

impl Place {
    /// The job moved on: it waits for [model], or [model] is reading it.
    pub fn observe(&self, model: &str, stage: ai::Stage) {
        if let Some(job) = self
            .queue
            .jobs()
            .list
            .iter_mut()
            .find(|j| j.key == self.key)
        {
            job.model = Some(model.to_string());
            job.started = (stage == ai::Stage::Asking).then(Instant::now);
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.queue.jobs().list.retain(|j| j.key != self.key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_receipt_is_claimed_by_one_read_at_a_time() {
        let queue = ReadingQueue::default();
        let held = queue.claim("a").unwrap();
        assert!(queue.claim("a").is_none());
        assert!(queue.claim("b").is_some());
        drop(held);
        assert!(queue.claim("a").is_some());
    }

    #[test]
    fn a_job_waits_is_read_and_leaves() {
        let queue = ReadingQueue::default();
        let (a, b, _c) = (queue.join("a"), queue.join("b"), queue.join("c"));
        assert_eq!(queue.waiting(), ["a", "b", "c"]);
        a.observe("local", ai::Stage::Asking);
        b.observe("local", ai::Stage::Waiting);
        let reading: Vec<_> = queue
            .reading()
            .into_iter()
            .map(|(id, _, m)| (id, m))
            .collect();
        assert_eq!(reading, [("a".to_string(), Some("local".to_string()))]);
        assert_eq!(queue.waiting(), ["b", "c"]);
        assert_eq!(
            queue.waiting_for(),
            [("b".to_string(), "local".to_string())]
        );
        a.observe("gemini", ai::Stage::Waiting);
        assert_eq!(
            queue.waiting(),
            ["a", "b", "c"],
            "a job between two models waits again"
        );
        drop(a);
        assert!(queue.reading().is_empty());
        drop(b);
        assert_eq!(queue.waiting(), ["c"]);
    }
}
