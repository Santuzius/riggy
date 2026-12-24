//! What Riggy does. The services know the ports of `riggy-domain`, never an adapter behind them.

mod audience;
mod riggy;
mod sessions;

pub use riggy::Riggy;
