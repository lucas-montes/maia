//! The statement sources the project knows, and the account root each one
//! belongs under. Shared because the desktop files dropped statements by
//! source, while the server parses them.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceId {
    CreditAgricole,
    Trading212,
    Firstrade,
}

impl SourceId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CreditAgricole => "credit_agricole",
            Self::Trading212 => "trading212",
            Self::Firstrade => "firstrade",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "credit_agricole" | "credit-agricole" | "ca" => Some(Self::CreditAgricole),
            "trading212" | "trading_212" | "t212" => Some(Self::Trading212),
            "firstrade" => Some(Self::Firstrade),
            _ => None,
        }
    }

    /// The source a file name declares, for the intake folder.
    ///
    /// The user renames an export to carry its source (`firstrade-2026-11.csv`,
    /// `t212_feb_aug.csv`, `ca-20261027.csv`) instead of dragging it into a
    /// `<source>/` subfolder. The stem is split on `[-_. ]` and **whole tokens**
    /// are matched against the aliases [`SourceId::parse`] already accepts —
    /// which is the point: `cash-flow.csv` must not read as Crédit Agricole
    /// because it happens to start with `ca`.
    ///
    /// `None` when nothing matches, and also when two different sources do: an
    /// ambiguous name is not a guess worth making. Intake is shared space, so
    /// the only licence here is to pick up files it can name with certainty.
    pub fn from_file_name(name: &str) -> Option<Self> {
        let stem = Path::new(name)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or(name);
        let tokens: Vec<String> = stem
            .split(['-', '_', '.', ' '])
            .filter(|token| !token.is_empty())
            .map(|token| token.to_ascii_lowercase())
            .collect();

        // Runs of adjacent tokens, longest first, because two of the aliases
        // are themselves two words (`credit_agricole`, `trading_212`) and the
        // separators that join them are the ones the name was split on.
        let mut found: Option<Self> = None;
        for width in (1..=tokens.len()).rev() {
            for window in tokens.windows(width) {
                let source =
                    Self::parse(&window.join("_")).or_else(|| Self::parse(&window.join("-")));
                let Some(source) = source else { continue };
                match found {
                    // Two different sources in one name: not a guess worth
                    // making, so the file is left alone.
                    Some(existing) if existing != source => return None,
                    _ => found = Some(source),
                }
            }
        }
        found
    }

    pub fn institution(self) -> &'static str {
        match self {
            Self::CreditAgricole => "Crédit Agricole",
            Self::Trading212 => "Trading 212",
            Self::Firstrade => "Firstrade",
        }
    }

    pub fn is_feed(self) -> bool {
        matches!(self, Self::Trading212)
    }

    /// Every known source, in dump-folder order. The lifecycle creates one
    /// subdirectory per entry so the user always has somewhere to drop files.
    pub fn all() -> [Self; 3] {
        [Self::CreditAgricole, Self::Trading212, Self::Firstrade]
    }

    /// What kind of institution this is: a bank, a broker, or a bank without
    /// branches.
    ///
    /// It says what the *root* is, not what an account holds. A Crédit
    /// Agricole account is cash or savings; a Firstrade account is cash or
    /// securities; both live under a root of their institution's kind.
    pub fn kind(self) -> &'static str {
        match self {
            Self::CreditAgricole => "bank",
            Self::Trading212 | Self::Firstrade => "broker",
        }
    }
}

/// The root a source's accounts belong under: its name and its kind.
///
/// A source the project does not know gets a root named after itself and the
/// catch-all kind — a bank without branches, which is what an account with an
/// unrecognised provider most likely is.
pub fn root_for_source(source: &str) -> (String, &'static str) {
    match SourceId::parse(source) {
        Some(id) => (id.institution().to_string(), id.kind()),
        None => (source.to_string(), "neobank"),
    }
}
