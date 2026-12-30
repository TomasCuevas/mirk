//! The interface's pure logic: everything a screen decides without drawing itself.
//!
//! Each module is a faithful port of one TypeScript module in `web/src/lib`, with the rules from that
//! module's own doc comments kept here and the cases from its test file ported beside the code. No
//! module in this crate depends on gpui or on a display, so the decisions can be tested in milliseconds
//! instead of through a window.

pub mod history;
pub mod onboarding;
pub mod reader_pages;
pub mod reader_progress;
pub mod reader_session;
pub mod screens;
pub mod update;
pub mod whats_new;
pub mod window;
