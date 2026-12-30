//! UI integration tests: one binary per crate. They cover what the forms send and, through
//! the accessibility tree, what the app shows; pixels are left to the `snapshots` example.

// `cfg(test)` marks the helpers as test code, where `clippy.toml` allows `unwrap`.
#[cfg(test)]
mod app;
#[cfg(test)]
mod card;
#[cfg(test)]
mod close_year;
#[cfg(test)]
mod cycle;
#[cfg(test)]
mod format;
#[cfg(test)]
mod forms;
#[cfg(test)]
mod health;
#[cfg(test)]
mod narrow;
#[cfg(test)]
mod paste;
#[cfg(test)]
mod reports;
#[cfg(test)]
mod screens;
#[cfg(test)]
mod settings;
#[cfg(test)]
mod waiting;
