//! What Riggy does. The services know the ports of `riggy-domain`, never an adapter behind them.

mod audience;
#[cfg(test)]
mod fakes;
mod pages;
mod pronunciation;
mod riggy;
mod sessions;
mod speech;

pub use pages::Entry;
pub use riggy::{Ports, Riggy};
