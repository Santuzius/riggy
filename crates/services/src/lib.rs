//! What Riggy does. The services know the ports of `riggy-domain`, never an adapter behind them.

mod audience;
pub mod employees;
#[cfg(test)]
mod fakes;
mod history;
mod presence;
mod pronunciation;
pub mod reading;
mod riggy;
pub mod search;
mod sessions;
mod sleep;
mod speech;

pub use riggy::{Ports, Riggy, Silence};
