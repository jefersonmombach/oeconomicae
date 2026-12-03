# Oeconomicae roadmap

**Stage: M5, Cards** · Last reviewed: 2026-12-03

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
| **M1** Domain model | Command registry; cycles and fiscal years on `chrono`; household; configuration (money accounts, sections with their attributes, recurring templates); entries, transfers, budgets, installments, statements, adjustments; balance rules | a synthetic household configured like the spreadsheet produces, in tests, the spreadsheet's cycle totals | **done** |
| **M2** Supabase | Schema, household RLS, constraints, audit log, functions, migrations; session refresh; async transport | the domain model reads and writes a local Supabase with RLS and constraints tested | **done** |
| **M3** Configuration | Fiscal-year setup screens: money accounts, sections, cycles, templates; start the year; copy to the next year | a fiscal year is configured and started in the app | **done** |
| **M4** Cycle view | The spreadsheet screen: Principal with "Executado", budgets, subsheet totals, transfers, carried balance, cycle closing against the bank balance | a cycle is planned, executed and closed in the app | **done** |
| **M5** Cards | Statements, move item to next statement, manual checking, automatic installments, statement payment | a card statement is checked and paid in the app | planned |
| **M6** Platforms | Web build, Android build, quick entry on the phone, household members, reports, CI | the app is used on the phone and in the browser | planned |

**Parity with the spreadsheet is reached at the end of M5**; M6 ships it.

## Current focus

M2, M3 and M4 finished on 2026-12-03 (gaps G7, G8, G9, G22, G19, G10): the database (local
stack only; not applied to the live project yet), the client, the Configurações screen where a
fiscal year is configured, started and copied, and the Ciclo screen where a cycle is planned,
executed and closed. Next, for M5:

1. Cards and statements (gaps G11).

## Later

Not scheduled: card statement PDF import with suggested matches, always approved by the user.

Not planned: importing the 2027 spreadsheet (the app starts from zero) and an iOS version.

## Revision history

- 2026-12-03: G10 done; M4 done; stage M5.
- 2026-12-03: G19 done; M3 done; stage M4.
- 2026-12-03: G22 done; M2 done; stage M3.
- 2026-12-03: G8 done.
- 2026-12-02: G9 done.
- 2026-12-02: G7 done.
- 2026-12-02: M1 done; stage M2.
- 2026-12-02: no double entry; new M3 for fiscal-year configuration before operation; accounting
  views (old M5) removed.
- 2026-12-02: no spreadsheet import and no iOS version.
- 2026-12-02: aligned with `docs/sheets/gemini.md`: milestones rebuilt around cycles, planning,
  cards and accounting views; platforms are web and Android; local persistence dropped.
- 2026-12-02: merged `docs/roadmap.md` into this file; one milestone scheme.
- 2026-11-16: first version.
