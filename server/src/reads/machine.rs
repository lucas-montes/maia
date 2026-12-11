//! Reading a document with models, as a state machine: pure, no I/O.
//!
//! The same machine serves receipts (a picture) and statement PDFs. What
//! differs is outside it: how a reading is checked ("passes"), what "apply"
//! does (match a receipt, stage a statement), and which models read.
//!
//! ```text
//! (none) --Enqueue--> Queued --Start--> Reading
//! Reading    --Answered: passes------------------> Settled
//! Reading    --Answered: fails, better models----> Escalating   (+ ReadBetter)
//! Reading    --Answered: fails, none-------------> NeedsReview
//! Escalating --Answered--------------------------> Settled | NeedsReview
//! Rereading  --Answered--------------------------> Settled | NeedsReview
//! Reading | Escalating | Rereading --AllFailed--> Settled | NeedsReview (a reading stays) | Failed (none)
//! Settled | NeedsReview | Failed --Enqueue------> Queued       (read again from the start)
//! Settled | NeedsReview | Failed --Reread-------> Rereading    (+ ReadWith model)
//! (none) | Settled | NeedsReview | Failed --ReadEach--> Rereading (+ ReadEach models)
//! Settled | NeedsReview --Choose-----------------> Settled | NeedsReview (+ Apply)
//! Settled | NeedsReview --Lock-------------------> Locked       (a confirmed receipt)
//! Locked     --Unlock----------------------------> Settled | NeedsReview
//! Queued | Reading | Escalating | Rereading --Restart--> Queued (a restart cut the job short)
//! Queued | Reading | Escalating | Rereading --Abandon--> Settled | NeedsReview | Failed
//! ```
//!
//! "Checking" and "applying" are not states: a check is a pure function of
//! the reading, and applying happens in the same transaction as the move.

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
    /// Waiting for a job slot.
    Queued,
    /// The first models are reading it.
    Reading,
    /// The first reading did not pass; the better models are reading it.
    Escalating,
    /// One model the user asked for is reading it.
    Rereading,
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
    pub const ALL: [State; 8] = [
        State::Queued,
        State::Reading,
        State::Escalating,
        State::Rereading,
        State::Settled,
        State::NeedsReview,
        State::Failed,
        State::Locked,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            State::Queued => "queued",
            State::Reading => "reading",
            State::Escalating => "escalating",
            State::Rereading => "rereading",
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
        matches!(
            self,
            State::Queued | State::Reading | State::Escalating | State::Rereading
        )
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
    /// Read it from the start with the first models.
    Enqueue,
    /// Its job got a slot.
    Start,
    /// A model answered. [passes]: the reading current after this answer
    /// passes its checks. [better]: better models are set up and may be used.
    Answered {
        passes: bool,
        better: bool,
    },
    /// Every model failed. [current]: whether the reading it still has
    /// passes, or `None` when it has none.
    AllFailed {
        current: Option<bool>,
    },
    /// Read it with this model, or the better list when `None`.
    Reread {
        model: Option<String>,
    },
    /// Read it with each of these models in turn, keeping every answer.
    ReadEach {
        models: Vec<String>,
    },
    /// The user chose a reading, merged several, or corrected one.
    Choose {
        passes: bool,
    },
    Lock,
    Unlock {
        passes: bool,
    },
    /// The process that was reading it ended: read it again from the start.
    Restart,
    /// The process that was reading it ended: give up that read. [current]
    /// as for `AllFailed`.
    Abandon {
        current: Option<bool>,
    },
}

/// What the driver does after a move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Wait for a slot, then read with the first models.
    ReadFirst,
    /// Read with the better models.
    ReadBetter,
    /// Read with this model, or the better list.
    ReadWith(Option<String>),
    /// Read with each of these models, one after the other; the best answer
    /// counts as the job's answer.
    ReadEach(Vec<String>),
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
            Event::Enqueue | Event::Reread { .. } | Event::ReadEach { .. } => "read it again",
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
    let refuse = |event| Err(Refused { from, event });
    let resting = |s: Option<State>| matches!(s, Some(Settled | NeedsReview | Failed));
    Ok(match (from, &event) {
        (None, Event::Enqueue) => (Queued, vec![Effect::ReadFirst]),
        (s, Event::Enqueue) if resting(s) => (Queued, vec![Effect::ReadFirst]),
        (Some(Queued), Event::Start) => (Reading, vec![]),

        (Some(Reading), Event::Answered { passes: true, .. }) => (Settled, vec![]),
        (
            Some(Reading),
            Event::Answered {
                passes: false,
                better: true,
            },
        ) => (Escalating, vec![Effect::ReadBetter]),
        (
            Some(Reading),
            Event::Answered {
                passes: false,
                better: false,
            },
        ) => (NeedsReview, vec![]),
        (Some(Escalating | Rereading), Event::Answered { passes, .. }) => {
            (State::resting(Some(*passes)), vec![])
        }
        (Some(Reading | Escalating | Rereading), Event::AllFailed { current }) => {
            (State::resting(*current), vec![])
        }

        (s, Event::Reread { model }) if resting(s) => {
            (Rereading, vec![Effect::ReadWith(model.clone())])
        }
        (s, Event::ReadEach { models }) if s.is_none() || resting(s) => {
            (Rereading, vec![Effect::ReadEach(models.clone())])
        }
        (Some(Settled | NeedsReview), Event::Choose { passes }) => {
            (State::resting(Some(*passes)), vec![Effect::Apply])
        }
        (Some(Settled | NeedsReview), Event::Lock) => (Locked, vec![]),
        (Some(Locked), Event::Unlock { passes }) => (State::resting(Some(*passes)), vec![]),
        (Some(s), Event::Restart) if s.busy() => (Queued, vec![Effect::ReadFirst]),
        (Some(s), Event::Abandon { current }) if s.busy() => (State::resting(*current), vec![]),
        _ => return refuse(event),
    })
}

/// Whether a new answer replaces the current reading: always on a first
/// read, otherwise only when it is better.
pub fn keeps(from: State, answer_is_better: bool) -> bool {
    match from {
        State::Reading => true,
        State::Escalating | State::Rereading => answer_is_better,
        _ => false,
    }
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

    #[test]
    fn a_first_reading_that_passes_settles() {
        assert_eq!(
            transition(None, Enqueue).unwrap(),
            (Queued, vec![Effect::ReadFirst])
        );
        assert_eq!(to(Some(Queued), Start), Reading);
        assert_eq!(
            to(
                Some(Reading),
                Answered {
                    passes: true,
                    better: true
                }
            ),
            Settled
        );
    }

    #[test]
    fn a_reading_that_fails_goes_to_the_better_models_when_there_are_some() {
        assert_eq!(
            transition(
                Some(Reading),
                Answered {
                    passes: false,
                    better: true
                }
            )
            .unwrap(),
            (Escalating, vec![Effect::ReadBetter])
        );
        assert_eq!(
            to(
                Some(Reading),
                Answered {
                    passes: false,
                    better: false
                }
            ),
            NeedsReview
        );
        assert_eq!(
            to(
                Some(Escalating),
                Answered {
                    passes: true,
                    better: true
                }
            ),
            Settled
        );
        assert_eq!(
            to(
                Some(Escalating),
                Answered {
                    passes: false,
                    better: true
                }
            ),
            NeedsReview,
            "no second escalation"
        );
    }

    #[test]
    fn when_every_model_fails_what_it_had_decides() {
        assert_eq!(to(Some(Reading), AllFailed { current: None }), Failed);
        assert_eq!(
            to(
                Some(Reading),
                AllFailed {
                    current: Some(true)
                }
            ),
            Settled,
            "a read again keeps its reading"
        );
        assert_eq!(
            to(
                Some(Escalating),
                AllFailed {
                    current: Some(false)
                }
            ),
            NeedsReview
        );
        assert_eq!(
            to(
                Some(Rereading),
                AllFailed {
                    current: Some(true)
                }
            ),
            Settled
        );
    }

    #[test]
    fn the_user_reads_again_chooses_and_confirms_only_when_nothing_is_reading() {
        for resting in [Settled, NeedsReview, Failed] {
            assert_eq!(to(Some(resting), Reread { model: None }), Rereading);
            assert_eq!(to(Some(resting), Enqueue), Queued);
        }
        assert_eq!(
            transition(
                Some(Settled),
                Reread {
                    model: Some("pro".into())
                }
            )
            .unwrap()
            .1,
            [Effect::ReadWith(Some("pro".into()))]
        );
        assert_eq!(
            transition(Some(NeedsReview), Choose { passes: true }).unwrap(),
            (Settled, vec![Effect::Apply])
        );
        assert_eq!(to(Some(Settled), Lock), Locked);
        assert_eq!(to(Some(Locked), Unlock { passes: false }), NeedsReview);
        for busy in [Queued, Reading, Escalating, Rereading] {
            for event in [
                Enqueue,
                Reread { model: None },
                Choose { passes: true },
                Lock,
            ] {
                let refused = transition(Some(busy), event).unwrap_err();
                assert!(refused.to_string().contains("being read"), "{refused}");
            }
        }
        for event in [Enqueue, Reread { model: None }, Choose { passes: true }] {
            assert!(
                transition(Some(Locked), event)
                    .unwrap_err()
                    .to_string()
                    .contains("confirmed")
            );
        }
        assert!(
            transition(Some(Failed), Choose { passes: true }).is_err(),
            "nothing to choose from"
        );
        assert!(transition(Some(Failed), Lock).is_err());
    }

    #[test]
    fn reading_with_each_model_is_a_reread_even_never_read() {
        let each = || ReadEach {
            models: vec!["a".into(), "b".into()],
        };
        for from in [None, Some(Settled), Some(NeedsReview), Some(Failed)] {
            assert_eq!(
                transition(from, each()).unwrap(),
                (
                    Rereading,
                    vec![Effect::ReadEach(vec!["a".into(), "b".into()])]
                )
            );
        }
        for busy in [Queued, Reading, Escalating, Rereading, Locked] {
            assert!(transition(Some(busy), each()).is_err());
        }
        assert_eq!(
            to(
                Some(Rereading),
                Answered {
                    passes: false,
                    better: true
                }
            ),
            NeedsReview
        );
    }

    #[test]
    fn a_restart_starts_an_interrupted_job_again() {
        for busy in [Queued, Reading, Escalating, Rereading] {
            assert_eq!(
                transition(Some(busy), Restart).unwrap(),
                (Queued, vec![Effect::ReadFirst])
            );
        }
        assert!(transition(Some(Settled), Restart).is_err());
        assert_eq!(
            to(
                Some(Rereading),
                Abandon {
                    current: Some(false)
                }
            ),
            NeedsReview
        );
        assert!(transition(Some(Settled), Abandon { current: None }).is_err());
    }

    #[test]
    fn answers_only_come_while_reading() {
        for resting in [Settled, NeedsReview, Failed, Locked, Queued] {
            assert!(
                transition(
                    Some(resting),
                    Answered {
                        passes: true,
                        better: false
                    }
                )
                .is_err(),
                "{resting:?}"
            );
            assert!(
                transition(Some(resting), AllFailed { current: None }).is_err(),
                "{resting:?}"
            );
        }
        assert!(transition(None, Start).is_err());
    }

    #[test]
    fn a_first_reading_is_always_kept_and_a_later_one_only_when_better() {
        assert!(keeps(Reading, false));
        assert!(keeps(Escalating, true) && !keeps(Escalating, false));
        assert!(keeps(Rereading, true) && !keeps(Rereading, false));
        assert!(!keeps(Settled, true));
    }

    #[test]
    fn the_upload_status_follows_the_state() {
        assert_eq!(State::ALL.map(upload_status), [4, 4, 4, 4, 2, 2, 3, 2]);
        for s in State::ALL {
            assert_eq!(State::parse(s.as_str()), Some(s));
        }
    }
}
