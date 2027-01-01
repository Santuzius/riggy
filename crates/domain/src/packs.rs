//! Parts that Riggy fetches by themselves and updates apart from itself: the search engine, and the plugins for websites.

use serde::{Deserialize, Serialize};

/// Such a part on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackState {
    /// It has come with the system, which updates it too.
    OfSystem,
    /// Riggy fetches and updates it.
    Own {
        /// The day it was made, as in "2027.01.31", maybe with the time; none if it is missing.
        version: Option<String>,
        update: Update,
    },
}

impl Default for PackState {
    fn default() -> Self {
        Self::Own {
            version: None,
            update: Update::None,
        }
    }
}

/// How far a new version is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Update {
    /// Nobody has asked for one, or the user has stopped it.
    None,
    /// Riggy asks which version is the newest.
    Asking,
    /// So many bytes of the whole are here.
    Coming { here: u64, whole: u64 },
    /// It is all here, and Riggy sees whether it works.
    Trying,
    /// The one that is here is the newest.
    Newest,
    /// It has not worked, and why.
    Failed(String),
}

impl Update {
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Asking | Self::Coming { .. } | Self::Trying)
    }
}
