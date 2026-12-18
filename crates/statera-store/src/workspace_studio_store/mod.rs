//! Tenant-isolated SQLite persistence for the Ring-1 `workspace-studio` plugin.
//!
//! Baseline reactions and steward changes call `allow_studio_action`.
//! Non-admins never receive `quiet_hygiene` from the cached snapshot.

mod mutations;
mod overview;
mod persist;
mod view;

pub use mutations::{WsAssignSteward, WsBaselineReaction, WsDecideSteward, WsEnrollSteward};
