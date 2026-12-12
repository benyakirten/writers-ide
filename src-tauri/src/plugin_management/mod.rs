//! Transport-independent bundled management models. No effects are executed here.
pub(crate) mod authority;
pub(crate) mod capacity;
pub(crate) mod lifecycle;
pub(crate) mod planner;
mod primitives;
pub(crate) mod receipts;
pub(crate) mod wire;
pub(crate) use primitives::*;
