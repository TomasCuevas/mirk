//! The library's pure logic: every decision the Biblioteca and Inicio screens make without drawing.
//!
//! Each module is a faithful port of one TypeScript module in `web/src/lib`, with the rules from that
//! module's own doc comments kept here and the cases from its test file ported beside it. Nothing here
//! depends on gpui or a display, so search, sorting, pagination, home categories, reading-progress
//! wording, the OKLab colour ramp and cover editor input are testable in milliseconds.

pub mod library;
mod text;
