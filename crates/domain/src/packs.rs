//! Parts that Riggy fetches by themselves and updates apart from itself: the search engine, the plugins for websites, and the browser that reads pages.

use serde::{Deserialize, Serialize};

/// Such a part on this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackState {
    pub present: Present,
    pub update: Update,
}

/// The version in use.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Present {
    #[default]
    Missing,
    /// It has come with the system, and Riggy has fetched none that is newer.
    OfSystem,
    /// Riggy has fetched it. The version is the day on which it was made, as in "2027.01.31", maybe with the time, or that of its makers, as in "159.0.8154.112".
    Fetched(String),
}

/// How far a new version is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Update {
    /// Nobody has asked for one, or the user has stopped it.
    #[default]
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
