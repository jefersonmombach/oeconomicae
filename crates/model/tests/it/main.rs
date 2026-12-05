//! Model integration tests: one binary per crate.

// `cfg(test)` marks the helpers as test code, where `clippy.toml` allows `unwrap`.
#[cfg(test)]
mod fixture;
#[cfg(test)]
mod ops;
#[cfg(test)]
mod reopen;
#[cfg(test)]
mod year;
