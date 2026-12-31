//! What Riggy does. The services know the ports of `riggy-domain`, never an adapter behind them.

mod audience;
#[cfg(test)]
mod fakes;
pub mod helpers;
mod pronunciation;
mod riggy;
mod sessions;
mod sleep;
mod speech;

pub use riggy::{Ports, Riggy, Silence};
