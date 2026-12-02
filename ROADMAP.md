# Oeconomicae roadmap

**Stage: M1, domain model** · Last reviewed: 2026-12-02

Oeconomicae turns a family finance spreadsheet into an app that keeps its per-cycle view, built
from sections the family configures per fiscal year: Rust and `egui` in the browser and on
Android, Supabase for login and data, online only.

What the app must do is defined in [`docs/sheets/gemini.md`](docs/sheets/gemini.md) and
[`docs/sheets/original.txt`](docs/sheets/original.txt). How far along it is:
[`docs/target-app-parity.md`](docs/target-app-parity.md). Ranked work list:
[`docs/gaps.md`](docs/gaps.md).

## Milestones

| Milestone | Scope | Done when | Status |
|---|---|---|---|
| **M0** Skeleton | Workspace, lints, `xtask`, `money`, `time`, `model`, Supabase sign-in, `egui` shell | the app starts, signs in and checks pass | **done** |
| **M1** Domain model | Command registry; cycles and fiscal years on `chrono`; household; configuration (money accounts, sections with their attributes, recurring templates); entries, transfers, budgets, installments, statements, adjustments; balance rules | a synthetic household configured like the spreadsheet produces, in tests, the spreadsheet's cycle totals | **in progress** |
| **M2** Supabase | Schema, household RLS, constraints, audit log, functions, migrations; session refresh; async transport | the domain model reads and writes a local Supabase with RLS and constraints tested | planned |
| **M3** Configuration | Fiscal-year setup screens: money accounts, sections, cycles, templates; start the year; copy to the next year | a fiscal year is configured and started in the app | planned |
| **M4** Cycle view | The spreadsheet screen: Principal with "Executado", budgets, subsheet totals, transfers, carried balance, cycle closing against the bank balance | a cycle is planned, executed and closed in the app | planned |
| **M5** Cards | Statements, move item to next statement, manual checking, automatic installments, statement payment | a card statement is checked and paid in the app | planned |
| **M6** Platforms | Web build, Android build, quick entry on the phone, household members, reports, CI | the app is used on the phone and in the browser | planned |

**Parity with the spreadsheet is reached at the end of M5**; M6 ships it.

## Current focus

1. ~~Command registry in `engine` (gaps G1)~~ — done 2026-12-02.
2. ~~Cycles and fiscal years in `oeconomicae-time`, on `chrono` (gaps G3)~~ — done 2026-12-02.
3. ~~Configuration and operation types in `oeconomicae-model` (gaps G2)~~ — done 2026-12-02.
4. ~~Balances, budget reserves and cycle totals in a new `analytics` crate (gaps G20)~~ — done
   2026-12-02.
5. Remove the engine's hardcoded accounts and period (gaps G4).

## Later

Not scheduled: card statement PDF import with suggested matches, always approved by the user.

Not planned: importing the 2027 spreadsheet (the app starts from zero) and an iOS version.

## Revision history

- 2026-12-02: no double entry; new M3 for fiscal-year configuration before operation; accounting
  views (old M5) removed.
- 2026-12-02: no spreadsheet import and no iOS version.
- 2026-12-02: aligned with `docs/sheets/gemini.md`: milestones rebuilt around cycles, planning,
  cards and accounting views; platforms are web and Android; local persistence dropped.
- 2026-12-02: merged `docs/roadmap.md` into this file; one milestone scheme.
- 2026-11-16: first version.
