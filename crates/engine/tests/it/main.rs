//! Engine integration tests: one binary per crate.

// `cfg(test)` marks the helpers as test code, where `clippy.toml` allows `unwrap`.
#[cfg(test)]
mod auth;
#[cfg(test)]
mod backup;
#[cfg(test)]
mod boundary;
#[cfg(test)]
mod cards;
#[cfg(test)]
mod close_year;
mod commands;
#[cfg(test)]
mod config;
#[cfg(test)]
mod health;
#[cfg(test)]
mod members;
#[cfg(test)]
mod profile;
#[cfg(test)]
mod records;
#[cfg(test)]
mod refresh;
#[cfg(test)]
mod reopen;
#[cfg(test)]
mod support;
#[cfg(test)]
mod year;
