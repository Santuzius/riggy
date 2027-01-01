//! Pages that were read a moment ago, so that nobody loads them twice.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a page is kept.
const KEPT: Duration = Duration::from_secs(10 * 60);
/// How many pages are kept at most.
const MOST_KEPT: usize = 40;
/// What is kept, or being loaded by whoever holds the lock.
type Place<T> = Arc<Mutex<Option<Arc<T>>>>;

/// Things by their key, each for a while.
pub(super) struct Shelf<T>(pub(super) Mutex<Vec<(String, Instant, Place<T>)>>);

impl<T> Default for Shelf<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T> Shelf<T> {
    /// What is kept under this key, or else what `load` returns. Whoever wants the same meanwhile waits for it.
    pub(super) fn kept(
        &self,
        key: &str,
        anew: bool,
        load: impl FnOnce() -> Result<T, String>,
    ) -> Result<Arc<T>, String> {
        let place = {
            let mut places = self.0.lock().unwrap();
            places.retain(|(name, since, _)| since.elapsed() < KEPT && !(anew && name == key));
            match places.iter().find(|(name, ..)| name == key) {
                Some((.., place)) => place.clone(),
                None => {
                    if places.len() >= MOST_KEPT {
                        places.remove(0);
                    }
                    let place = Place::default();
                    places.push((key.into(), Instant::now(), place.clone()));
                    place
                }
            }
        };
        let mut content = place.lock().unwrap();
        if let Some(content) = content.as_ref() {
            return Ok(content.clone());
        }
        // A failure is not kept, so the next one tries again.
        let loaded = Arc::new(load()?);
        *content = Some(loaded.clone());
        Ok(loaded)
    }
}
