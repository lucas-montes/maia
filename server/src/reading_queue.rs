//! Which receipts are being read now, and which wait, in their real order.
//!
//! In memory only: it describes jobs of this process. After a restart
//! `resume_unfinished` queues the unfinished receipts again, which fills it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

struct Job {
    key: u64,
    receipt_id: String,
    started: Option<Instant>,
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
        let mut jobs = self.jobs();
        let key = jobs.next_key;
        jobs.next_key += 1;
        jobs.list.push(Job { key, receipt_id: receipt_id.to_string(), started: None });
        Place { queue: self.clone(), key }
    }

    /// The receipts being read, with how long for in milliseconds.
    pub fn reading(&self) -> Vec<(String, u64)> {
        self.jobs()
            .list
            .iter()
            .filter_map(|j| Some((j.receipt_id.clone(), j.started?.elapsed().as_millis() as u64)))
            .collect()
    }

    /// The receipts waiting for a turn, next one first.
    pub fn waiting(&self) -> Vec<String> {
        self.jobs().list.iter().filter(|j| j.started.is_none()).map(|j| j.receipt_id.clone()).collect()
    }
}

impl Place {
    /// Its turn came.
    pub fn start(&self) {
        if let Some(job) = self.queue.jobs().list.iter_mut().find(|j| j.key == self.key) {
            job.started = Some(Instant::now());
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
    fn a_job_waits_is_read_and_leaves() {
        let queue = ReadingQueue::default();
        let (a, b, _c) = (queue.join("a"), queue.join("b"), queue.join("c"));
        assert_eq!(queue.waiting(), ["a", "b", "c"]);
        a.start();
        assert_eq!(queue.reading().iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["a"]);
        assert_eq!(queue.waiting(), ["b", "c"]);
        drop(a);
        assert!(queue.reading().is_empty());
        drop(b);
        assert_eq!(queue.waiting(), ["c"]);
    }
}
