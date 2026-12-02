# Oeconomicae architecture

Last reviewed: 2026-12-02

This document has two parts: what the code does **today**, and the **target design** it grows
towards. Anything not in "Current state" is planned, not built. Keep the two apart: when a planned
piece lands, move it up.

## Current state (2026-12-02)

| Crate | Layer | What it does |
|---|---|---|
| `oeconomicae-money` | L0 | `CurrencyCode` (3 ASCII letters + decimal scale), `Money` (`i128` minor units), `checked_add` / `checked_sub` / `checked_neg` with currency-mismatch and overflow errors |
| `oeconomicae-time` | L0 | `CivilDate`, `YearMonth`, validation. Calendar math is hand-written (see gaps G3) |
| `oeconomicae-model` | L1 | `Account`, `AccountKind`, `Split`, `Transaction::try_new` (rejects unbalanced or mixed-currency splits) |
| `oeconomicae-storage` | L4 | `SupabaseConfig` from a `.properties` file; `SupabaseAuthClient::sign_in_with_password` over `ureq` on native targets, an "unsupported" error on `wasm32` |
| `oeconomicae-engine` | L5 | `Session` with two hardcoded demo accounts, an overview summary, Supabase session state, and `dispatch` for `app.noop` and `auth.signOut` |
| `oeconomicae-ui-egui` | L6 | `OeconomicaeApp`: login screen (sign-in on a background thread), sidebar with seven screens (placeholders), `theme::Tokens` dark/light, `UiState` |
| `apps/oeconomicae` | app | Desktop binary; reads `--config`, `OECONOMICAE_CONFIG` or `./supabase.properties` |
| `xtask` | tool | `layers`, `ci`, `wasm`, `version` |

There is no ledger persistence, no command registry, no importer and no web app yet.

## Target design

### Principles

- **Engine first.** Every feature is reachable without a GUI: from tests, a CLI and (later) an
  automation interface. The GUI is one client of `Session`.
- **Everything is a command.** Each user-visible action has a stable id
  (`<domain>.<noun>.<verb>`, e.g. `ledger.transaction.record`), typed JSON params, an `enabled`
  predicate and a `run` function. Menus, shortcuts and the CLI dispatch the same ids.
- **No floating-point money.** Fixed-point minor units with the currency carried alongside;
  conversions go through explicit FX rate snapshots.
- **Double entry.** Every transaction's splits sum to zero per currency. Unbalanced data cannot be
  committed.
- **Determinism.** The same operations, rates and clock give the same output on every target. The
  clock is injected; nothing below `engine` reads the system time.
- **Portable.** Linux, Windows `x86_64` and `i686`, `wasm32-unknown-unknown`. Platform I/O (files,
  HTTP, secrets, clock) reaches the engine through traits the app injects.

### Crates and layers

`cargo xtask layers` enforces the layers registered in `xtask/src/layers.rs`. A crate depends only
on lower layers. Planned crates are created only when there is code for them.

```text
L0  money, time                      built
    ofx, csv-table                   planned: standalone parsers, no workspace deps
L1  model                            built (minimal)
L2  ops                              planned: reversible operations, undo/redo
    analytics                        planned: balances and monthly totals the spreadsheet computes
    reconcile, autocat, forecast,    later: see ROADMAP.md › Later
    triggers
L3  format                           planned: native file format
    viewmodels, charting             planned: UI-ready tables and series
L4  storage                          built (auth only); planned: local store + Supabase sync
    importers                        planned: spreadsheet import first, then OFX/CSV
    exporters                        later
L5  engine                           built (minimal)
L6  ui-egui                          built (shell)
    automation, testkit              planned
app oeconomicae                      built
    oeconomicae-cli, oeconomicae-web planned
```

Rules:

1. Nothing below L6 depends on `egui`, `eframe`, `winit` or `rfd`.
2. `ofx` and `csv-table` depend on no workspace crate, so they stay reusable.
3. Everything up to `engine` builds for `wasm32-unknown-unknown`. Native-only code (blocking HTTP,
   SQLite) sits behind `cfg(not(target_arch = "wasm32"))` or a Cargo feature.
4. C dependencies only behind features in I/O crates, never on by default for `wasm32`.

### Engine / UI seam

```rust
impl Session {
    pub fn dispatch(&mut self, id: &str, params: &serde_json::Value) -> Result<serde_json::Value, EngineError>;
    pub fn commands(&self) -> &[CommandSpec];
    // read-only projections for the UI: overview, register rows, monthly matrix…
}
```

Pure view state (active screen, theme, window size, form text) lives in `ui-egui/src/state.rs`.
Anything that changes numbers, filters or selection goes through `Session`.

### Document model

- `Transaction { date, description, splits }`, `Split { account_id, amount, memo }`,
  `Account { id, name, kind, currency, locked }`. Categories are accounts of kind income/expense.
- Budgets, payees and attachments are added when a spreadsheet feature needs them
  (`docs/target-app-parity.md`).
- Transactions are partitioned by `YearMonth` so a change in one month only recomputes that month
  and the running balances after it. Partitions are `Arc`-shared so snapshots (undo, background
  work) are cheap.

### Operations and history

Every change is an operation that returns its inverse. A user action records at most one history
step (a whole import is one step). Undo/redo works on those steps.

### Analytics

Monthly totals per category and running balances per account, computed incrementally per
partition. A naive full recomputation is kept as a test oracle: tests on generated ledgers check
that the incremental result equals the naive one.

### Persistence and sync

See `docs/supabase.md`. Local storage keeps the app usable offline; Supabase holds the account,
sync data and attachments.

### Testing

| Kind | What |
|---|---|
| Unit | Per crate, next to the code: money arithmetic across scales, calendar edge cases, zero-sum |
| Oracle | Incremental analytics vs. naive recomputation on generated ledgers |
| Engine | One integration binary per crate (`tests/it/main.rs`): dispatch commands, check balances, undo, redo |
| Hostile input | Every command with empty, out-of-range and wrong-type params returns `Err`, never panics |
| Import | Synthetic spreadsheet fixture imports with cent-exact totals |

## Open decisions

1. **Source of truth.** Local-first (local store is authoritative, Supabase syncs) or
   server-first (Supabase is authoritative, local store is a cache). This decides the sync and
   conflict design in `docs/supabase.md`. Leaning: local-first.
2. **Local store.** SQLite on native and OPFS on the web, or one portable snapshot format on both.
3. **UI language.** Portuguese only, or translatable with English keys (see `docs/ui-design.md`).

## Revision history

- 2026-12-02: rewritten. Split current state from target design; removed features copied from
  another project's scale (Monte Carlo, Bayesian classifier, portfolio returns, 150+ commands);
  added open decisions.
- 2026-11-16: first version.
