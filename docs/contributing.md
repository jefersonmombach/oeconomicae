# Contributing

The short rules are in `AGENTS.md`. This file holds the detail behind them, the "adding a command"
steps and the PR checklist. Build and run instructions are in `docs/development.md`.

## Never crash

A malformed file, bad params, a corrupt config, a network error or a full disk produces an error
the user can act on, never a panic.

- Workspace lints deny `clippy::unwrap_used`, `expect_used`, `panic`, `unimplemented`, `todo` and
  `unreachable`, and every crate root repeats them in `#![deny(...)]`. `clippy.toml` allows
  `unwrap`, `expect` and `panic` in tests only. `unsafe_code` is `forbid`.
- Return the crate's error type and propagate with `?`. Use `ok_or(..)?`,
  `let .. else { return Err(..) }` or `if let`. Use `unwrap_or*` only where the fallback is truly
  correct, never one that silently changes a balance or drops a split.
- The one exception is a provably infallible literal: `#[allow(clippy::expect_used)]` plus
  `.expect("why it cannot fail")`. Prefer this over a fallback function that hides the case.
- Indices and sizes from files, params or arithmetic on them: `get()` instead of `[i]` or `[a..b]`;
  slice strings only at char boundaries; `checked_*` / `saturating_*` for lengths and offsets;
  reject absurd row or column counts before allocating.
- Bound recursion with a depth limit or a seen-set (nothing in the model is recursive today; keep it that way or add a limit).
- Lock poisoning: `lock().unwrap_or_else(PoisonError::into_inner)`. Thread joins and channel
  receives are `Result`s; handle the disconnected case.
- Every crash fix ships with a test that panicked before the fix.

## Money and dates

- `Money` is integer minor units (centavos) with its `CurrencyCode`. Arithmetic is `checked_*`
  and fails on currency mismatch. Never use floats, `usize` or `isize` for amounts.
- The app works in BRL only. Keep the currency on `Money`, but do not build conversion or other
  multi-currency features. In the database, amounts are `NUMERIC(14,2)`; convert to and from
  centavos exactly, never through a float.
- Splitting an amount (installments, shares) must keep the total: the leftover centavos go to the
  first part. Test that the parts sum to the total.
- Dates are `oeconomicae_time::CivilDate`; periods are cycles (free start and end dates, contiguous
  within a fiscal year), not calendar months. Calendar arithmetic belongs in `oeconomicae-time`,
  built on `chrono`. The clock is injected, so tests are deterministic.

## Privacy

- Never commit the real spreadsheet, statements, account numbers, CPF/CNPJ, balances, or names of
  family members, employers or merchants, in code, fixtures, tests, logs or screenshots.
  Spreadsheet and statement files (`*.xlsx`, `*.ods`, `*.ofx`) and `private/` are gitignored for
  this reason; un-ignore a synthetic fixture explicitly.
- Build fixtures from synthetic data with the same structure as the real file.
- Do not log tokens, passwords or amounts with payee names.

## Layering

Put logic in the lowest crate that fits: centavos math in `money`, dates and cycles in `time`,
configuration and operation types and their invariants in `model`, recurring items, installments,
budget reserves and the open-statement budget in `planning`, balances, the cycle view and reports in
`analytics`, Supabase calls in `storage`. `engine` wires
them into commands; `ui-egui` only draws and dispatches. Planned crates are listed in
`docs/architecture.md` › Crates and layers. Run `cargo xtask layers` after adding a dependency.

## Adding a command

1. Put the logic in the lowest fitting crate, with unit tests.
2. Add a `CommandSpec` to `crates/engine/src/<area>_cmds.rs`, exposed through that module's
   `specs()`. A new module is declared in `crates/engine/src/lib.rs` and appended to the list in
   `registry()` (`crates/engine/src/commands.rs`).
3. The UI calls `Session::dispatch(id, &params)` and shows the `Err` to the user; it never calls the
   logic directly. `Session::check_enabled(id)` tells it whether to grey a control.

A `CommandSpec` has:

- `id`: `<domain>.<noun>.<verb>`, stable once released;
- `label`, `menu` path and default `shortcut`;
- `params`: a short schema string, e.g. `{"entryId":uuid,"amountMinor":i64,"date":date}`, or
  `{}` (validate with `commands::no_params`);
- `enabled`: returns `Err(reason)` when the command is unavailable (greys the menu item);
- `run`: validates params, writes through `storage` in one atomic call, returns JSON, and refuses
  to change a closed cycle, or configuration while the fiscal year operates.

Tests for a command, in `crates/engine/tests/it/`: behaviour, a closed cycle or frozen
configuration is rejected without changes, and bad params return `Err` without changing state.
Every registered command is also run automatically against hostile params in every session state
(`every_command_survives_hostile_params_in_every_state`); add a state there when a new one matters.

## UI

- Colours and sizes come from `theme::Tokens`; add a token rather than a literal.
- Check both themes and both layouts (wide and phone): `cargo run -p oeconomicae-ui-egui
  --example snapshots` pictures the login screen and every sidebar screen; for a signed-in
  Configurações, run the app and take a screenshot.
- Amounts and dates on screen and in messages go through `Money::to_br_string` and the
  `to_br_string` of `oeconomicae-time` (see `docs/ui-design.md` › Language and number format).
- Use synthetic data in screenshots. Attach them to the PR description; do not commit them.

## Commits and pull requests

- Commit subjects follow Conventional Commits with the crate as scope:
  `feat(money): add checked_mul_ratio`, `fix(storage): reject empty anon key`.
- One logical change per PR. Refactors and behaviour changes are separate.
- Keep the tree building at every commit.
- PR description, in order:
  1. what the user gains;
  2. `Fixes #N.` or `Part of #N.` and what is left;
  3. what changed and why it is this wide;
  4. the test and what it checks;
  5. verification: which checks ran, which did not and why.

## Checks by area

| Changed | Run |
|---|---|
| Any crate | `cargo test -p <crate>`, `cargo clippy -p <crate> --all-targets -- -D warnings`, `cargo xtask layers` |
| `crates/` up to `engine` | also `cargo xtask wasm` |
| A new crate | register it in `xtask/src/layers.rs`, add `[lints] workspace = true` |
| `supabase/` | `supabase db reset`, `supabase test db`, `supabase db lint` (local stack) |
| Before a PR | `cargo xtask ci`, `cargo xtask wasm`; CI runs them and the database checks again |

## Revision history

- 2026-12-04: the `snapshots` example pictures every screen.
- 2026-12-04: the `snapshots` example; one pt-BR format.
- 2026-12-04: CI runs the checks on every push to `main` and every pull request.
- 2026-12-02: no double entry; sections are configuration; commands respect frozen configuration.
- 2026-12-02: aligned with `docs/sheets/gemini.md`: BRL only, cycles, planning layer, commands write
  through Supabase (no undo history).
- 2026-12-02: rewritten against the code that exists; removed references to tools and files that
  do not exist yet; added the privacy section.
