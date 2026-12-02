# Oeconomicae roadmap

**Stage: M1, spreadsheet inventory and core model** · Last reviewed: 2026-12-02

Oeconomicae replaces a personal finance spreadsheet (`finanças_2026.xlsx`) with a native,
double-entry finance app in Rust: `egui`/`eframe` on Linux and Windows (`x86_64`, `i686`), the
same code in the browser through WebAssembly, and Supabase for accounts, sync and attachments.

The goal is **parity with the spreadsheet**: every calculation, monthly view and report it has,
listed in [`docs/target-app-parity.md`](docs/target-app-parity.md). The ranked work list is
[`docs/gaps.md`](docs/gaps.md).

## Milestones

| Milestone | Scope | Done when | Status |
|---|---|---|---|
| **M0** Skeleton | Workspace, lints, `xtask` (layers, ci, wasm), `money`, `time`, `model`, Supabase sign-in, `egui` shell | the app starts, signs in and checks pass | **done** |
| **M1** Inventory and core | Spreadsheet inventory; command registry; `time` on `chrono`; categories in the model | every spreadsheet tab is described and mapped to a feature | **in progress** |
| **M2** Ledger | Local persistence, reversible operations with undo/redo, monthly totals and balances with an oracle test | transactions can be entered, saved, reopened and undone | planned |
| **M3** Spreadsheet import | Importer for the spreadsheet's structure, verified cent-exact on a synthetic fixture | importing gives the same totals as the spreadsheet | planned |
| **M4** Supabase sync | Schema, RLS, migrations, sync between devices, token storage | two devices see the same ledger | planned |
| **M5** Screens | Register, monthly matrix, overview, account list, reports | everything the spreadsheet shows is visible in the app | planned |
| **M6** Platforms | CI; Windows `x86_64`/`i686` builds; web app with async sign-in | release builds for the three targets | planned |

**Parity is reached at the end of M5.** M6 makes it shippable.

## Current focus

1. Fill in `docs/target-app-parity.md` from the spreadsheet (structure only, no values).
2. Command registry in `engine` (gaps G1), so new features land as commands.
3. Move `oeconomicae-time` onto `chrono` (gaps G3) and remove the engine's hardcoded currency,
   accounts and period (gaps G4).
4. Decide the source of truth for sync (`docs/architecture.md` › Open decisions).

## Later (after parity)

Ideas beyond the spreadsheet, not scheduled: OFX/CSV bank import, statement reconciliation,
automatic categorization, cash-flow forecasts, alerts, PDF/CSV export, a headless CLI and an
automation interface.

## Revision history

- 2026-12-02: merged `docs/roadmap.md` into this file; one milestone scheme (M0–M6); M0 marked done;
  features beyond the spreadsheet moved to "Later".
- 2026-11-16: first version.
