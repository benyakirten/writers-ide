//! Internal bundled management models and an opt-in real-registry owner.
//! Production startup and native window effects remain disconnected.
pub(crate) mod authority;
pub(crate) mod capacity;
pub(crate) mod lifecycle;
pub(crate) mod owner;
pub(crate) mod planner;
mod primitives;
pub(crate) mod receipts;
pub(crate) mod session_close;
pub(crate) mod session_startup;
pub(crate) mod wire;
pub(crate) use primitives::*;
