//! Private session-only close controls. The future native driver authenticates
//! actual callers and serializes access; this module does not install hooks.
pub(crate) mod codec;
pub(crate) mod core;
pub(crate) mod transport;
