# Oeconomicae roadmap

**Stage: M1, domain model** · Last reviewed: 2026-12-02

Oeconomicae turns a family finance spreadsheet into a double-entry finance app that keeps the
spreadsheet's per-cycle view: Rust and `egui` in the browser and on Android, Supabase for login
and data, online only.

What the app must do is defined in [`docs/sheets/gemini.md`](docs/sheets/gemini.md) and
[`docs/sheets/original.txt`](docs/sheets/original.txt). How far along it is:
[`docs/target-app-parity.md`](docs/target-app-parity.md). Ranked work list:
[`docs/gaps.md`](docs/gaps.md).

## Milestones

| Milestone | Scope | Done when | Status |
|---|---|---|---|
| **M0** Skeleton | Workspace, lints, `xtask`, `money`, `time`, `model`, Supabase sign-in, `egui` shell | the app starts, signs in and checks pass | **done** |
| **M1** Domain model | Command registry; cycles and fiscal years on `chrono`; household, chart of accounts, journal entries; planning (templates, planned items, envelopes); cards, statements, installment plans | a synthetic household's cycle view, computed in tests, matches hand-computed spreadsheet totals | **in progress** |
| **M2** Supabase | Schema, household RLS, posting functions, migrations; session refresh; async transport | the domain model reads and writes a local Supabase with RLS tested | planned |
| **M3** Cycle view | The spreadsheet screen: Principal block, "Executado", envelopes, card totals, carried balance | a cycle is planned and executed end to end in the app | planned |
| **M4** Cards | Statements, move item to next statement, manual reconciliation, automatic installments | a card statement is checked and paid in the app | planned |
| **M5** Accounting views | Chart of accounts, ledger, trial balance, DRE, account statement | the reports balance for a synthetic year | planned |
| **M6** Platforms | Web build, Android build, mobile quick entry, household members, CI | the app is used on the phone and in the browser | planned |

**Parity with the spreadsheet is reached at the end of M4**; M5 adds the accounting views the
spreadsheet never had, and M6 ships it.

## Current focus

1. Command registry in `engine` (gaps G1).
2. Cycles and fiscal years in `oeconomicae-time`, on `chrono` (gaps G2, G3).
3. Ledger and planning types in `oeconomicae-model` (gaps G2).
4. Remove the engine's hardcoded accounts and period (gaps G4).

## Later

Not scheduled: card statement PDF import with suggested matches, always approved by the user.

Not planned: importing the 2027 spreadsheet (the app starts from zero) and an iOS version.

## Revision history

- 2026-12-02: no spreadsheet import and no iOS version.
- 2026-12-02: aligned with `docs/sheets/gemini.md`: milestones rebuilt around cycles, planning,
  cards and accounting views; platforms are web and Android; local persistence dropped.
- 2026-12-02: merged `docs/roadmap.md` into this file; one milestone scheme.
- 2026-11-16: first version.
