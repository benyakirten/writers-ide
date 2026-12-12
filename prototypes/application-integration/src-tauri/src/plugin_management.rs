//! Only the shared lifecycle model and its scalar inputs. No registry-backed owner.
#[path = "../../../../src-tauri/src/plugin_management/primitives.rs"]
mod primitives;
pub(crate) use primitives::*;
#[path = "../../../../src-tauri/src/plugin_management/lifecycle/mod.rs"]
pub(crate) mod lifecycle;
