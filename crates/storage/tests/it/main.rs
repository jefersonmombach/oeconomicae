//! Storage integration tests: one binary per crate.

// `cfg(test)` marks the helpers as test code, where `clippy.toml` allows `unwrap`.
#[cfg(test)]
mod client;
#[cfg(test)]
mod config;
#[cfg(test)]
mod rows;
#[cfg(test)]
mod token_store;
#[cfg(test)]
mod transport;
