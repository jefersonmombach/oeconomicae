//! UI integration tests: one binary per crate. They cover what the forms send, not drawing.

// `cfg(test)` marks the helpers as test code, where `clippy.toml` allows `unwrap`.
#[cfg(test)]
mod card;
#[cfg(test)]
mod cycle;
#[cfg(test)]
mod format;
#[cfg(test)]
mod forms;
#[cfg(test)]
mod settings;
