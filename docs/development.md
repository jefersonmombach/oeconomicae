# Development guide

Build, run, configure and test Oeconomicae. Rules are in `AGENTS.md` and `docs/contributing.md`.

## Prerequisites

- Rust stable (pinned by `rust-toolchain.toml`; the workspace needs 1.85+, edition 2024).
- Linux: windowing and GPU headers for `winit`/`wgpu`:
  ```sh
  sudo apt install pkg-config libxkbcommon-dev libwayland-dev libx11-dev libegl1-mesa-dev
  ```
- Extra targets, when you need them:
  ```sh
  rustup target add wasm32-unknown-unknown        # cargo xtask wasm
  rustup target add i686-pc-windows-msvc x86_64-pc-windows-msvc
  ```

## Build and run

```sh
cargo run -p oeconomicae                                   # desktop app
cargo run -p oeconomicae -- --config supabase.properties   # with a Supabase project
```

The app looks for its Supabase configuration in this order:

1. `--config <file>` or `--config=<file>`;
2. the `OECONOMICAE_CONFIG` environment variable;
3. `./supabase.properties`, if it exists.

Without one, the login screen shows a hint to pass `--config` and sign-in does nothing. A local
mode without Supabase is planned (gaps G6).

### Supabase configuration

```sh
cp supabase.properties.example supabase.properties
```

Fill in `supabase.url` and `supabase.anon_key` from your project's API settings. The file is
gitignored. Only the anon (publishable) key belongs here, never the `service_role` key. More in
`docs/supabase.md`.

## Build profiles

`[profile.dev]` uses `opt-level = 1` for workspace crates and `2` for dependencies, so debug builds
stay usable. Use `--release` for timing.

## `cargo xtask`

```sh
cargo xtask layers    # check crate layering against xtask/src/layers.rs
cargo xtask wasm      # cargo check --workspace --target wasm32-unknown-unknown (excluding xtask);
                      # currently fails on apps/oeconomicae, the crates pass (gaps G17)
cargo xtask ci        # fmt --check, clippy -D warnings, tests, layers
cargo xtask version   # print the workspace version
```

## Tests

```sh
cargo test --workspace                   # everything
cargo test -p oeconomicae-money          # one crate
cargo test -p oeconomicae-money --lib    # skip doctests while iterating
```

Unit tests live next to the code in `#[cfg(test)] mod tests`. Integration tests, when a crate needs
them, go in one binary per crate: `crates/<name>/tests/it/main.rs`.

## Cross-platform checks

```sh
cargo xtask wasm
cargo check --workspace --exclude xtask --target i686-pc-windows-msvc   # needs the target installed
```

Cross-checking Windows from Linux only type-checks; linking needs a Windows toolchain.

## Debugging

- `RUST_LOG` is not wired yet; there is no logging crate in the workspace.
- To try sign-in without your real project, create a separate Supabase project (or a local one
  with the Supabase CLI) and point `--config` at it.

## Revision history

- 2026-12-02: rewritten to describe only commands and flags that exist. Removed the planned CLI,
  control channel, MCP, corpus, web build and debug variables; they return here when they land.
