//! Reading a document with models, as a state machine: pure, no I/O.
//!
//! The same machine serves receipts (a picture) and statement PDFs. What
//! differs is outside it: how a reading is checked ("passes"), what "apply"
//! does (match a receipt, stage a statement), and the strategy that reads.
//!
//! ```text
//! (none) | Settled | NeedsReview | Failed --Read(strategy)--> Queued   (+ Read)
//! Queued     --Start------------------------------------------> Reading
//! Reading    --Finished-----------------> Settled | NeedsReview (a reading) | Failed (none)
//! Settled | NeedsReview --Choose-----------------------------> Settled | NeedsReview (+ Apply)
//! Settled | NeedsReview --Lock-------------------------------> Locked   (a confirmed receipt)
//! Locked     --Unlock----------------------------------------> Settled | NeedsReview
//! Queued | Reading --Restart---------------------------------> Queued   (+ Read, carrying on)
//! Queued | Reading --Abandon---------------------------------> Settled | NeedsReview | Failed
//! ```
//!
//! While Reading, the strategy's steps answer one by one; each answer may
//! become the current reading ([keeps]) without a move. "Checking" and
//! "applying" are not states: a check is a pure function of the reading, and
//! applying happens in the same transaction as the move.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Receipt,
    Statement,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Receipt => "receipt",
            Kind::Statement => "statement",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Waiting for a job slot, with the strategy to read it.
    Queued,
    /// The strategy's steps are reading it.
    Reading,
    /// The current reading passes its checks.
    Settled,
    /// The current reading does not pass; the user decides.
    NeedsReview,
    /// No model could read it, and there is no reading.
    Failed,
    /// Confirmed by the user (receipts): nothing changes it until reopened.
    Locked,
}

impl State {
    pub const ALL: [State; 6] = [
        State::Queued,
        State::Reading,
        State::Settled,
        State::NeedsReview,
        State::Failed,
        State::Locked,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            State::Queued => "queued",
            State::Reading => "reading",
            State::Settled => "settled",
            State::NeedsReview => "needs_review",
            State::Failed => "failed",
            State::Locked => "locked",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == value)
    }

    /// A model is at work on it, or about to be.
    pub fn busy(self) -> bool {
        matches!(self, State::Queued | State::Reading)
    }

    fn resting(passes: Option<bool>) -> State {
        match passes {
            Some(true) => State::Settled,
            Some(false) => State::NeedsReview,
            None => State::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Read it with this strategy (an `ai_strategies` id), from its first step.
    Read {
        strategy: String,
    },
    /// Its job got a slot.
    Start,
    /// The strategy is done with it. [current]: whether the reading it has
    /// now passes, or `None` when it has none.
    Finished {
        current: Option<bool>,
    },
    /// The user chose a reading, merged several, or corrected one.
    Choose {
        passes: bool,
    },
    Lock,
    Unlock {
        passes: bool,
    },
    /// The process that was reading it ended: carry on with the same
    /// strategy, from the steps it had not done.
    Restart,
    /// The process that was reading it ended: give up that read. [current]
    /// as for `Finished`.
    Abandon {
        current: Option<bool>,
    },
}

/// What the driver does after a move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Wait for a slot, then run the strategy's steps not done yet.
    Read,
    /// Make the chosen reading current and apply it.
    Apply,
}

/// Why an event does not apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub from: Option<State>,
    pub event: Event,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match &self.event {
            Event::Read { .. } => "read it again",
            Event::Choose { .. } => "change its reading",
            Event::Lock => "confirm it",
            Event::Unlock { .. } => "reopen it",
            _ => "do that",
        };
        match self.from {
            Some(s) if s.busy() => write!(f, "it is being read; {what} once that is done"),
            Some(State::Locked) => write!(f, "it is confirmed; reopen it to {what}"),
            Some(s) => write!(
                f,
                "cannot {what} while it is {}",
                s.as_str().replace('_', " ")
            ),
            None => write!(f, "it has not been read; cannot {what}"),
        }
    }
}

impl std::error::Error for Refused {}

/// The move [event] makes from [from] (`None`: no record yet).
pub fn transition(from: Option<State>, event: Event) -> Result<(State, Vec<Effect>), Refused> {
    use State::*;
    let resting = matches!(from, None | Some(Settled | NeedsReview | Failed));
    Ok(match (from, &event) {
        (_, Event::Read { .. }) if resting => (Queued, vec![Effect::Read]),
        (Some(Queued), Event::Start) => (Reading, vec![]),
        (Some(Reading), Event::Finished { current }) => (State::resting(*current), vec![]),
        (Some(Settled | NeedsReview), Event::Choose { passes }) => {
            (State::resting(Some(*passes)), vec![Effect::Apply])
        }
        (Some(Settled | NeedsReview), Event::Lock) => (Locked, vec![]),
        (Some(Locked), Event::Unlock { passes }) => (State::resting(Some(*passes)), vec![]),
        (Some(s), Event::Restart) if s.busy() => (Queued, vec![Effect::Read]),
        (Some(s), Event::Abandon { current }) if s.busy() => (State::resting(*current), vec![]),
        _ => return Err(Refused { from, event }),
    })
}

/// Whether a new answer replaces the current reading: always when there is
/// none, otherwise only when it is better.
pub fn keeps(has_current: bool, answer_is_better: bool) -> bool {
    !has_current || answer_is_better
}

/// `receipts.upload_status`, which the phone and the desktop list read: `4`
/// while a model is at work, `3` when it failed, `2` otherwise.
pub fn upload_status(state: State) -> i64 {
    match state {
        s if s.busy() => 4,
        State::Failed => 3,
        _ => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Event::*;
    use State::*;

    fn to(from: Option<State>, event: Event) -> State {
        transition(from, event.clone())
            .unwrap_or_else(|e| panic!("{from:?} --{event:?}--> refused: {e}"))
            .0
    }

    fn read() -> Event {
        Read {
            strategy: "s".into(),
        }
    }

    #[test]
    fn a_document_is_read_with_a_strategy_then_rests_by_its_reading() {
        assert_eq!(
            transition(None, read()).unwrap(),
            (Queued, vec![Effect::Read])
        );
        assert_eq!(to(Some(Queued), Start), Reading);
        assert_eq!(
            to(
                Some(Reading),
                Finished {
                    current: Some(true)
                }
            ),
            Settled
        );
        assert_eq!(
            to(
                Some(Reading),
                Finished {
                    current: Some(false)
                }
            ),
            NeedsReview
        );
        assert_eq!(to(Some(Reading), Finished { current: None }), Failed);
    }

    #[test]
    fn any_resting_document_can_be_read_again_but_not_a_busy_or_confirmed_one() {
        for from in [Settled, NeedsReview, Failed] {
            assert_eq!(to(Some(from), read()), Queued);
        }
        for from in [Queued, Reading] {
            let refused = transition(Some(from), read()).unwrap_err();
            assert_eq!(
                refused.to_string(),
                "it is being read; read it again once that is done"
            );
        }
        assert_eq!(
            transition(Some(Locked), read()).unwrap_err().to_string(),
            "it is confirmed; reopen it to read it again"
        );
    }

    #[test]
    fn the_user_chooses_and_confirms_only_when_nothing_is_reading() {
        assert_eq!(
            transition(Some(NeedsReview), Choose { passes: true }).unwrap(),
            (Settled, vec![Effect::Apply])
        );
        assert_eq!(to(Some(Settled), Choose { passes: false }), NeedsReview);
        assert!(transition(Some(Reading), Choose { passes: true }).is_err());
        assert_eq!(to(Some(Settled), Lock), Locked);
        assert!(transition(Some(Failed), Lock).is_err());
        assert_eq!(to(Some(Locked), Unlock { passes: false }), NeedsReview);
        assert!(transition(Some(Locked), Choose { passes: true }).is_err());
    }

    #[test]
    fn a_restart_carries_on_or_gives_up_an_interrupted_read() {
        for from in [Queued, Reading] {
            assert_eq!(
                transition(Some(from), Restart).unwrap(),
                (Queued, vec![Effect::Read])
            );
            assert_eq!(
                to(
                    Some(from),
                    Abandon {
                        current: Some(false)
                    }
                ),
                NeedsReview
            );
        }
        assert!(transition(Some(Settled), Restart).is_err());
        assert!(transition(Some(Settled), Abandon { current: None }).is_err());
    }

    #[test]
    fn a_strategy_finishes_only_while_reading() {
        for from in [None, Some(Queued), Some(Settled), Some(Locked)] {
            assert!(
                transition(
                    from,
                    Finished {
                        current: Some(true)
                    }
                )
                .is_err()
            );
        }
        assert!(transition(None, Start).is_err());
    }

    #[test]
    fn a_first_reading_is_always_kept_and_a_later_one_only_when_better() {
        assert!(keeps(false, false));
        assert!(keeps(true, true));
        assert!(!keeps(true, false));
    }

    #[test]
    fn the_upload_status_follows_the_state() {
        assert_eq!(upload_status(Queued), 4);
        assert_eq!(upload_status(Reading), 4);
        assert_eq!(upload_status(Failed), 3);
        assert_eq!(upload_status(Settled), 2);
        assert_eq!(upload_status(Locked), 2);
    }
}
