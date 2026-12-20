//! Shippable features, one folder each (see docs/feature-split-plan.md). Each is re-exported from
//! `lib.rs` under its old name, so `crate::<feature>` paths keep working while code moves.
pub mod fitness;
pub mod library;
pub mod breach;
pub mod meeting_vault;
pub mod voice;
pub mod mail;
pub mod routines;
pub mod notes;
