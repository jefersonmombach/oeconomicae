# Oeconomicae architecture

Last reviewed: 2026-12-02

Two parts: what the code does **today**, and the **target design**. Anything not in "Current
state" is planned. The requirements behind the target design are `docs/sheets/gemini.md` and
`docs/sheets/original.txt`; this document says how the code meets them.

## Current state (2026-12-02)

| Crate | Layer | What it does |
|---|---|---|
| `oeconomicae-money` | L0 | `CurrencyCode` (3 ASCII letters + decimal scale), `Money` (`i128` minor units), `checked_add` / `checked_sub` / `checked_neg` with currency-mismatch and overflow errors |
| `oeconomicae-time` | L0 | `CivilDate`, `YearMonth`, validation. Calendar math is hand-written (gaps G3) |
| `oeconomicae-model` | L1 | `Account`, `AccountKind` (asset, liability, income, expense, equity), `Split`, `Transaction::try_new` (rejects unbalanced or mixed-currency splits) |
| `oeconomicae-storage` | L4 | `SupabaseConfig` from a `.properties` file; `SupabaseAuthClient::sign_in_with_password` over `ureq` on native targets, an "unsupported" error on `wasm32` |
| `oeconomicae-engine` | L5 | `Session` with two hardcoded demo accounts, an overview summary, Supabase session state, and `dispatch` for `app.noop` and `auth.signOut` |
| `oeconomicae-ui-egui` | L6 | `OeconomicaeApp`: login screen (sign-in on a background thread), sidebar with seven placeholder screens, `theme::Tokens` dark/light, `UiState` |
| `apps/oeconomicae` | app | Desktop binary for development; reads `--config`, `OECONOMICAE_CONFIG` or `./supabase.properties` |
| `xtask` | tool | `layers`, `ci`, `wasm`, `version` |

No domain model beyond accounts and transactions, no database schema, no web or Android app.

## Target design

### Principles

- **Double entry underneath, spreadsheet on top.** The ledger is strict double entry; the main
  screen is the spreadsheet's per-cycle view, computed from the ledger and the planning layer.
- **Ledger and planning are separate.** The ledger holds only what happened; card purchases
  post when their statement is paid. Planned values, budgets and future installments live in the planning layer and
  never touch the trial balance.
- **Online only.** Supabase is the single store. No local database, no sync, no offline queue.
- **Rules in Rust, atomicity in the database.** The Rust core validates and builds entries; one
  database function writes an entry with all its lines in a transaction, and a constraint rejects
  unbalanced entries.
- **Exact money.** Integer centavos in Rust, `NUMERIC(14,2)` in PostgreSQL. BRL only.
- **Everything is a command.** Each user action has a stable id (`<domain>.<noun>.<verb>`), JSON
  params, an `enabled` predicate and a `run` function, so the UI and tests use the same path.
- **One UI code base.** `egui`/`eframe` compiled to WebAssembly for the browser and to Android.
  No iOS version. A desktop build exists for development.

### Domain model

**Household and fiscal years**

- `Household`: the family; `Member`: a Supabase user who belongs to it. All data belongs to a
  household. Every row records who created and last changed it.
- `FiscalYear`: a year's set of **cycles**. The 2027 fiscal year starts with the first 2027
  cycle (24-Dez-2026), not on 1 January.
- `Cycle`: start and end date. Cycles of a fiscal year are contiguous and do not overlap; every
  date maps to exactly one cycle.
- `ChartOfAccounts`: several may exist; exactly one is active per fiscal year.

**Ledger**

- `Account`: kind (asset, liability, equity, income, expense), belongs to a chart of accounts.
  Initial accounts: Bradesco checking (asset), one credit card (liability), Fundo de Reserva
  (asset), opening balance (equity), and income/expense categories.
- `JournalEntry`: date, description, two or more `JournalLine`s (account, debit or credit amount).
  Debits equal credits.

**Planning**

- `RecurringTemplate`: an item that repeats each cycle (salary, bills, subscriptions), with an
  estimated amount and the accounts it posts to.
- `PlannedItem`: one item in one cycle's Principal block: description, planned in/out amount,
  `executed` flag and, once executed, the journal entry it produced. Created from a template or
  by hand.
- `Envelope`: budget per cycle for Débito, Crédito and Combustível, with its spending entries.
  The balance (`budget − spent`) is planning data and drops as each purchase is entered. A
  cycle's Crédito envelope holds the purchases of the statement paid in that cycle, so purchases
  made during a cycle use the **next** cycle's envelope (the open statement).
- `InstallmentPlan`: card purchase, total, number of installments; generates one parcel per
  statement (`1/10`…`10/10`), with the leftover centavos on the first.

**Cards**

- `Card`: a liability account plus closing and due days.
- `Statement`: one per card per closing: closing date, due date, items, paid amount.
- A credit purchase belongs to one statement; "move to next statement" changes that link (and
  the envelope it counts against), never the purchase date.
- Nothing on a card reaches the ledger before its statement is paid; between payments the card's
  ledger balance is zero and the open statement lives in planning.

### How the spreadsheet maps to entries

| Action | Ledger entry |
|---|---|
| Opening balance (first cycle) | debit checking, credit equity |
| Execute an income item | debit checking, credit income |
| Execute an expense item | debit expense, credit checking |
| Reserve-fund withdrawal | debit checking, credit Fundo de Reserva |
| Débito or Combustível spending | debit expense, credit checking, when entered |
| Crédito purchase | none until its statement is paid; counted in the envelope at once |
| Pay a statement | one entry for all its items (Crédito purchases, parcels, subscriptions): debit each item's expense, credit the card; and debit the card, credit checking. Checking the statement earlier only corrects planned amounts |

### Cycle view (the spreadsheet screen)

Computed for one cycle from planned items, envelopes, statements and the ledger:

1. **Saldo Transferido**: the previous cycle's closing balance, planned and actual (first cycle:
   the opening entry).
2. **Principal**: planned items with planned and actual columns.
3. **Card and envelope totals**: Crédito (statement planned / actual), Parceladas, Combustível,
   Débito.
4. **Envelope reserves**: `max(0, budget − spent)` for each envelope, planned column only.
5. **Totals and cycle balance**: `carried + in − out`, planned and actual. The whole balance
   carries over (the spreadsheet's "Poupança" sweep is dropped).

Inside an envelope block the balance may go negative; in the Principal block the reserve never
does.

### Accounting views

Chart of accounts, general ledger, trial balance, income statement (DRE) and account statement,
per cycle or fiscal year.

### Crates and layers

`cargo xtask layers` enforces the layers registered in `xtask/src/layers.rs`. The "`core` crate"
of `gemini.md` is the set of crates up to `engine`. Planned crates are created only when there is
code for them; a new one is registered in `layers.rs` first.

```text
L0  money                built: centavos arithmetic
    time                 built: dates; planned: cycles, fiscal years (on chrono)
L1  model                built (minimal); planned: household, ledger, planning and card types
L2  planning             planned: recurring instances, installment schedules, envelope reserves
    analytics            planned: cycle view, trial balance, DRE, account statements
    reconcile            later: matching statement lines to planned items
L4  storage              built (auth); planned: PostgREST reads, RPC writes, async transport
    importers            later: card statement PDF (the spreadsheet is not imported)
L5  engine               built (minimal); planned: command registry, session over storage
L6  ui-egui              built (shell)
    testkit              planned: synthetic households and spreadsheets for tests
app oeconomicae          built: desktop, for development
    oeconomicae-web      planned: wasm32 build
    oeconomicae-android  planned: Android build
```

Rules:

1. Nothing below L6 depends on `egui`, `eframe`, `winit` or `rfd`.
2. Everything up to `engine` builds for `wasm32-unknown-unknown`. Native-only code sits behind
   `cfg(not(target_arch = "wasm32"))`.
3. Network calls go through a transport trait the app injects, so the same code runs natively, in
   the browser and on Android. The UI never blocks on the network.

### Engine / UI seam

```rust
impl Session {
    pub fn dispatch(&mut self, id: &str, params: &serde_json::Value) -> Result<serde_json::Value, EngineError>;
    pub fn commands(&self) -> &[CommandSpec];
    // read-only projections: cycle view, statements, ledger, reports…
}
```

Pure view state (active screen, theme, form text) lives in `ui-egui/src/state.rs`.

### Testing

| Kind | What |
|---|---|
| Unit | Next to the code: centavos arithmetic, cycle contiguity, installment split with leftover centavos, zero-sum |
| Cycle view | A synthetic household whose cycle view matches hand-computed spreadsheet totals |
| Engine | One integration binary per crate (`tests/it/main.rs`): dispatch commands against a fake store |
| Hostile input | Every command with empty, out-of-range and wrong-type params returns `Err`, never panics |
| Database | RLS and the posting function tested against a local Supabase (`supabase start`) |

## Open decisions

None at the moment. Settled decisions are listed in `docs/sheets/gemini.md` › section 5: parcels
post when the statement is paid, the app starts from zero (no spreadsheet import), and there is no
iOS version.

## Revision history

- 2026-12-02: everything on a card posts on statement payment; Crédito envelope of the open
  statement.
- 2026-12-02: open decisions settled: parcels post on statement payment, no spreadsheet import,
  no iOS.
- 2026-12-02: aligned with `docs/sheets/gemini.md`: online only, egui on web and Android, cycles
  instead of months, ledger/planning split, household, cards and statements; dropped local
  persistence, undo history, multi-currency and desktop targets.
- 2026-12-02: split current state from target design.
- 2026-11-16: first version.
