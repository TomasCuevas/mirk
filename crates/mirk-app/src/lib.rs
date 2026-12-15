//! The headless application layer both shells share.
//!
//! [`commands`] holds the logic behind every screen command as plain functions that take their
//! collaborators as arguments, [`shell`] holds the window actions and tray vocabulary the shells
//! share, and [`layout`] turns the four window layouts into logical pixels. Nothing here knows a
//! windowing toolkit: the Tauri shell wraps these functions in `#[tauri::command]` handlers and the
//! GPUI shell calls them directly, so both shells answer from the same decisions.

pub mod commands;
pub mod layout;
pub mod shell;
