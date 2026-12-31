//! Files the app makes for the user to take out of it. Today: tables of text as a PDF
//! ([`pdf::render`]). What goes in them is decided by the caller.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

pub mod pdf;
mod text;
