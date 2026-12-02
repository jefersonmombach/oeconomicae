# Gaps

Last reviewed: 2026-12-02

What stands between the code today and parity with the spreadsheet, ranked. Pick from the top.
Each entry says where the gap is and what "done" means. When you close one, mark it done with the
date and add a line to the revision history.

## P0: foundation (blocks everything else)

### G1. Command registry
`Session::dispatch` (`crates/engine/src/lib.rs`) matches two string ids and takes no params.
Done: a `CommandSpec` registry (id, label, menu, shortcut, params schema, `enabled`, `run`) as in
`docs/contributing.md` › Adding a command, with the UI dispatching through it and a test that
every command returns `Err`, not a panic, for empty and wrong-type params.

### G2. Spreadsheet inventory
`docs/target-app-parity.md` is an empty template, so parity cannot be measured.
Done: every tab, calculation and report of the spreadsheet is described there (structure only)
and mapped to a planned feature.

### G3. Calendar math is hand-written
`crates/time/src/lib.rs` implements leap years and month lengths itself.
Done: `oeconomicae-time` wraps `chrono` (checked with `cargo xtask wasm`), keeping its own
`CivilDate` / `YearMonth` API.

### G4. Engine hardcodes data and has non-terminating fallbacks
`Session::with_supabase_config` creates two demo accounts in BRL and fixes the period to 2026-11.
`unreachable_fallback_currency` and `fallback_period` call themselves if construction fails, which
would overflow the stack instead of returning an error.
Done: accounts come from storage (or an explicit demo constructor used by tests), the period comes
from an injected clock, and the fallbacks are replaced by `#[allow(clippy::expect_used)]` on the
literal or by an error.

### G17. `cargo xtask wasm` fails on the desktop binary
`xtask wasm` checks the whole workspace except `xtask`, so it also checks `apps/oeconomicae`,
which calls `eframe::run_native` (native only) and fails. The library crates pass (checked
2026-12-02). Done: `xtask wasm` excludes native-only apps (or the app gates its native entry point)
and the command passes.

### G5. No CI
There is no `.github/workflows/`. Done: a workflow running `cargo xtask ci` and `cargo xtask wasm`
on Linux, plus a Windows `i686` build.

## P1: ledger core

### G6. No persistence and no local mode
Nothing is saved. `AuthScreenState::LocalMode` exists but the login screen cannot reach it.
Done: a storage trait with a local implementation, and a way to use the app without Supabase.

### G7. Operations, undo and analytics
No `ops` or `analytics` crate. Done: reversible operations with one history step per action;
monthly totals per category and running balances, checked against a naive recomputation.

### G8. Categories, budgets and the rest of the model
`model` has accounts, splits and transactions only. Done: whatever `docs/target-app-parity.md`
needs (categories, planned amounts per month, recurring entries…).

### G9. Spreadsheet importer
Done: an importer for the spreadsheet's structure and a synthetic fixture (committed, no real
data) that imports with cent-exact totals.

## P2: Supabase

### G10. Session handling
The Supabase session lives only in memory: no token refresh, no secure storage, no sign-up or
password reset. The password stays in `UiState` after a failed sign-in.
Done: refresh before expiry, tokens in the OS keyring on desktop, the password cleared after every
attempt.

### G11. Web sign-in
On `wasm32`, `SupabaseAuthClient` returns an "unsupported" error, and `ui-egui` signs in on a
`std::thread`, which the browser does not provide. Done: an async HTTP transport behind a trait,
used on both targets.

### G12. Schema, RLS and sync
Nothing exists on the database side. Done: as described in `docs/supabase.md`.

## P3: UI, tools and platforms

### G13. Screens
Only login, overview text and the account list render. Done: the screens in `docs/ui-design.md`,
each traced to the spreadsheet.

### G14. Text and number format
UI strings are hardcoded Portuguese; amounts are not formatted by locale. Done: locale-aware
number and date formatting; a decision on translation (`docs/architecture.md` › Open decisions).

### G15. Visual check tool
No offscreen snapshot example. Done: an `ui-egui` example that renders a screen with synthetic
data to a PNG in both themes.

### G16. Web and CLI apps
`apps/oeconomicae-web` and `apps/oeconomicae-cli` do not exist.

## Revision history

- 2026-12-02: rewritten from the code as it is; removed items that were already done (workspace,
  `xtask`) and items copied from another project's scale.
- 2026-11-16: first version.
