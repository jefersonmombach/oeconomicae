# Spreadsheet parity

Status: **not started** · Last reviewed: 2026-12-02

The target is `finanças_2026.xlsx`, the spreadsheet Oeconomicae replaces. This document describes
**what the spreadsheet does**, in our own words, and maps each part to a feature. It is how parity
is measured (`ROADMAP.md`, gaps G2).

## Rules

- **Structure only, never values.** Write tab names, what a row and a column mean, what a formula
  computes and which cells are totals. Do not copy amounts, balances, account numbers, names,
  payees or anything that identifies a person or bank account.
- The spreadsheet itself is never committed (it is covered by `*.xlsx` in `.gitignore`).
- Parity tests use a **synthetic fixture** with the same structure and made-up numbers.

## Tabs

One row per tab.

| Tab | Purpose | Rows are | Columns are | Feature in Oeconomicae | Status |
|---|---|---|---|---|---|
| _(to fill in)_ | | | | | missing |

## Calculations

One row per distinct formula pattern (not per cell).

| Where | What it computes | Inputs | Feature / crate | Status |
|---|---|---|---|---|
| _(to fill in)_ | | | | missing |

## Views and reports

Charts, summaries, conditional formatting that carries meaning (e.g. red when over budget).

| Where | What it shows | Screen in Oeconomicae | Status |
|---|---|---|---|
| _(to fill in)_ | | | missing |

## Workflows

How the spreadsheet is used month to month: what is typed in, what is copied from bank
statements, what is rolled over to the next month.

- _(to fill in)_

## Status summary

Status per row: `missing`, `partial` or `done`. Parity = done rows / all rows, counted over the
three tables above.

## Revision history

- 2026-12-02: template created.
