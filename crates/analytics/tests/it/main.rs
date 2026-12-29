//! Analytics integration tests: one binary per crate.

// `cfg(test)` marks the helpers as test code, where `clippy.toml` allows `unwrap`.
#[cfg(test)]
mod card;
#[cfg(test)]
mod household;
#[cfg(test)]
mod movements;
#[cfg(test)]
mod numbers;
#[cfg(test)]
mod reports;
