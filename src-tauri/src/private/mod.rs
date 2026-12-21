//! The private layer: finance and home-lab code that is never exported (see docs/feature-split-plan.md).
//! The public build replaces this folder with stubs from `ops/public-overrides/src-tauri/src/private/`.
//! Each module is re-exported from `lib.rs` under its old name, so `crate::<module>` paths keep working.
pub mod finance_brief;
pub mod homelab;
pub mod patch_watch;
pub mod troubleshoot;

/// The public build has no private Needs-you providers.
pub fn register_briefings() {}
