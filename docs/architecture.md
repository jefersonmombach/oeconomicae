# Oeconomicae architecture

Last reviewed: 2026-12-02

Two parts: what the code does **today**, and the **target design**. Anything not in "Current
state" is planned. The requirements behind the target design are `docs/sheets/gemini.md` and
`docs/sheets/original.txt` (where they differ, the decisions in `gemini.md` §5 win); this document
says how the code meets them.

## Current state (2026-12-02)

| Crate | Layer | What it does |
|---|---|---|
| `oeconomicae-money` | L0 | `CurrencyCode` (3 ASCII letters + decimal scale), `Money` (`i128` minor units), `checked_add` / `checked_sub` / `checked_neg` with currency-mismatch and overflow errors; `split` into parts that keep the total (remainder on the first); `CurrencyCode::BRL`; decimal text both ways (`from_decimal_str`, `to_decimal_string`); the Brazilian text the screens and messages show (`to_br_string`, `1.234,56`) |
| `oeconomicae-time` | L0 | `CivilDate` on `chrono` (no clock), `YearMonth`, `Cycle` (inclusive dates), `FiscalYear` (contiguous cycles; gaps and overlaps rejected; date → cycle lookup, for defaults only); `CivilDate::parse_iso`; `Timestamp` (RFC 3339 text from the database) and `LocalDateTime` (it on the user's wall clock); Brazilian text for dates, times and cycles (`to_br_string`: `24/12/2026`, `24/12/2026 10:19`, `24/Dez a 23/Jan`) |
| `oeconomicae-model` | L1 | Typed UUID ids; `Configuration` (`MoneyAccount`, `Section` with its attributes, `RecurringTemplate`) and its validation; `FiscalYearBook` (configuring → operating ⇄ reopened → closed, frozen configuration, copy to next year, entry and transfer checks); `InUse` (what a reopened year's records use and may not change); `Entry`, `Transfer`, `Budget`, `InstallmentPlan` (parcels), `Statement`, `Adjustment`; `settles_into` (the checking account a section's entries count in) |
| `oeconomicae-analytics` | L2 | `Records` of a year; `balance` (opening + settled entries + transfers + adjustments of a cycle and the ones before; every record is in the cycle it was recorded in, a card purchase on a statement in the statement's); `budget_status` (budget, spent, remaining, reserve); `cycle_totals` (carried, Principal, transfers, sub-sheets, reserves, adjustments, planned and actual closing); `report` (each section and its items as inflows and outflows, planned and actual, for a cycle or the year; transfers and adjustments are not inflows or outflows) and `balance_history` (each money account at the end of every cycle); `movements` (what moved a money account's balance, by cycle then date, each with the balance after it); `card_statement` (a card's statement for a cycle: its items, purchases minus refunds, and what is checked) |
| `oeconomicae-storage` | L4 | `SupabaseConfig` from a `.properties` file (read from disk, or from the HTTP response the web app fetches); `HttpTransport` (non-blocking, callback-based: `ureq` on a worker thread natively, `fetch` on `wasm32`; `platform_transport()`); `SupabaseClient`: password sign-in, sign-up, token refresh, sign-out, the theme and the font size in the user's Auth profile (`save_theme`, `save_font_size`, read back with the session as `dark_theme` and `FontSize`), PostgREST (`rest`) and RPC (`rpc`), `list_households` (with members and pending invitations), `my_invites`, `list_years` and `load_year` (a whole fiscal year in one request); the row codec (`RowWriter` writes each model type as its row, `LoadedYear` reads a year back through the model's constructors, with the year it was copied from, the origin of each copied account and section, and who created and last changed each entry; amounts as decimal text); `TokenStore` (`FileTokenStore` natively, `BrowserTokenStore` on the web) for the saved sign-in |
| `oeconomicae-exporters` | L4 | `pdf::render`: tables of text as an A4 PDF (`pdf-writer`), each part on a new page, column titles repeated, pages numbered; the text is in the readers' built-in Helvetica, so a character outside `WinAnsiEncoding` becomes `?` |
| `oeconomicae-engine` | L5 | `Session`: injected `Clock` (`FixedClock` for tests; it also gives the UTC offset that shows the database's timestamps in local time) and `IdSource` (ids for new rows; `SequentialIds` for tests), the loaded fiscal year and its records (`YearData`; loaded from Supabase after sign-in, or the synthetic demo household via `load_demo`), current cycle, `cycle_totals`, `report` and `balance_history`, overview, the `SupabaseClient` and the signed-in user (refreshed before expiry, resumed from a `TokenStore`); after sign-in, the fiscal year that holds today (else the latest) loaded from Supabase; requests run in the background and `Session::poll` applies their results (`SessionEvent`); the command registry (`commands.rs`: `CommandSpec`, `Session::dispatch(id, params)`, `check_enabled`) with `auth.signIn`, `auth.signUp`, `auth.signOut`, `profile.setTheme` and `profile.setFontSize` (kept in the user's Auth profile), the household's members (`member.invite/cancelInvite/remove`, `invite.accept`; the household, its members, the user's role and the invitations waiting for a user with no household are read after sign-in; only the owner sets up years, closes cycles and manages members), the fiscal-year commands (`household.create`, `year.create/open/setCycles/start/reopen/resume/copyToNext`) the configuration commands (`account`, `section`, `template` `.save/.remove`) and the record commands of an operating year (`entry.add/update/execute/unexecute/remove`, `transfer.add/remove`, `budget.set`, `cycle.addRecurring`, `cycle.close`; closed cycles are locked), and the card commands (`statement.create/pay`, `entry.check`, `entry.moveToNextStatement`, `installment.add`): each change is checked by the model on a copy, written in one request, then the year list and the year are reloaded; the year boundary (`carry.rs`): a configuring year copied from another loads that one too, shows the balances its accounts will open with, and `year.start` carries the installment parcels still to pay; `entry_authorship` (who created and changed an entry, by e-mail and local time; the household is read again when a year names an unknown author) |
| `oeconomicae-ui-egui` | L6 | `OeconomicaeApp`: login screen (sign-in through `auth.signIn`, account creation through `auth.signUp`, polled every frame), sidebar, the Ciclo screen (`cycle.rs`: the cycle table with Executado, transfers, sub-sheet totals and reserves, the cycle balance; sub-sheets with budgets, spendings and the open statement's budget; closing against the bank balance; rows built by a pure function; `print.rs`: Imprimir, the chosen cycles as a PDF saved through the injected `FileSaver`), the Cartão screen (`card.rs`: a card's statement for a cycle, its items checked, corrected and moved, payment, installment purchases), the Configurações screen (`settings.rs`: household, invitations to accept, Família (members, invitations; the owner invites and removes), fiscal years, cycles, accounts, sections, templates, start, copy to next year; read-only once the year operates, and for members); hovering an entry in Ciclo or Cartão shows who created and changed it, `forms.rs` (form contents → command params) and `format.rs` (`1.234,56`, `dd/mm/aaaa` and cycles shown, and typed text read back), the Relatórios screen (`reports.rs`: Entradas and Saídas by section and item, planned and actual, for a cycle or the year; balances at the end of each cycle so far), the Lançar screen (`quick_entry.rs`: an entry in a few fields, with what is left of the budget it counts against), the Contas screen (`accounts.rs`: balances today and a money account's movements), the Orçamentos screen (`budgets.rs`: each budget cycle by cycle), the Saúde screen (`health.rs`: the engine's `health.check` outcomes, and what the injected `PageProbe` reads from the browser, and the backup of the database, saved through the injected `FileSaver`), the Preferências screen (`preferences.rs`: theme and font size; the font size is egui's zoom factor, so the whole UI scales), the menu that pastes into a pressed text field (`paste.rs`, through the injected `ClipboardReader`), `theme::Tokens` dark/light (the system's until the user chooses; a signed-in user's choice comes from their profile), `UiState` |
| `apps/oeconomicae` | app | The web app and the desktop binary, from one crate. Shared: `LocalClock` (today's local date; the browser's on the web) and `RandomIds` (`crypto.getRandomValues` on the web), the only places that read the clock and randomness. Web (`src/web.rs`, built with Trunk from `index.html`): fetches `supabase.properties` from beside the page, keeps the sign-in in `localStorage`, reads the clipboard for Colar, draws on the page's canvas. Desktop (`src/desktop.rs`, for development): reads `--config`, `OECONOMICAE_CONFIG` or `./supabase.properties`; `--demo` loads the demo household and skips sign-in; opens maximized |
| `xtask` | tool | `layers`, `ci`, `wasm`, `version` |
| `supabase/` | database | Migrations: schema, RLS by household, invariants (frozen configuration, closed-cycle locks, audit log) and functions (`create_household`, `start_fiscal_year`, `copy_fiscal_year`, `pay_statement`, `close_cycle`); pgTAP tests. Local only; the app does not use them yet |

## Target design

### Principles

- **Spreadsheet first, configurable.** The main screen is the spreadsheet's per-cycle view. Its
  blocks are **sections** whose behaviour comes from a closed list of attributes, configured per
  fiscal year. No chart of accounts, no double entry (decided 2026-12-02, `gemini.md` §5).
- **Balances are safe by rule.** Balances are always computed, transfers are atomic, planned
  values never touch balances, closed cycles are locked, and every change is audited
  (`gemini.md` §2.4).
- **Configuration before operation.** A fiscal year starts only when its sections, money accounts,
  cycles and recurring templates are configured. During the year the configuration is frozen;
  it can be adjusted for the next year, or by reopening the year until its last cycle
  ends (what the records use keeps its behaviour). Changing it never rewrites past years or
  what was recorded.
- **Online only.** Supabase is the single store. No local database, no sync, no offline queue.
- **Rules in Rust, atomicity in the database.** The Rust core validates; database functions write
  multi-row operations (transfers, statement payments) in one transaction and constraints reject
  data that breaks the safety rules.
- **Exact money.** Integer centavos in Rust, `NUMERIC(14,2)` in PostgreSQL. BRL only.
- **Everything is a command.** Each user action has a stable id (`<domain>.<noun>.<verb>`), JSON
  params, an `enabled` predicate and a `run` function, so the UI and tests use the same path.
- **One UI code base.** `egui`/`eframe` compiled to WebAssembly for the browser, on the computer
  and on the phone. No Android or iOS version. A desktop build exists for development.

### Domain model

**Household and fiscal year**

- `Household`: the family; `Member`: a Supabase user who belongs to it. All data belongs to a
  household. Every change records who made it, when, and the previous value.
- `FiscalYear`: a year's set of cycles (the 2027 year starts with the first 2027 cycle,
  24-Dez-2026). States: **configuring** → **operating** → **closed**. It moves to operating only
  when its configuration is complete, and to closed, for good, only when every cycle is closed; it is created as a copy of the previous year's
  configuration.
- `Cycle`: start and end date. Cycles of a fiscal year are contiguous and do not overlap; every
  date maps to exactly one cycle. States: open → closed.

**Configuration (per fiscal year, frozen while operating)**

- `MoneyAccount`: where money really is: checking account or credit card (with closing and due
  days, and the checking account it is paid from; a card never holds a balance itself). Initial set: Bradesco checking, one card, Fundo de Reserva. Each has an opening balance
  for the fiscal year.
- `Section`: name, order, and the attributes of `gemini.md` §2.2:

  | Attribute | Values |
  |---|---|
  | `display` | `principal_rows` (items listed in the Principal block) or `subsheet` (shown in Principal by its total) |
  | `direction` | `in`, `out`, `both` |
  | `means` | a money account (checking or card) |
  | `settlement` | `on_execute` (Executado check), `immediate`, `on_statement_payment` (card means only) |
  | `budget` | none, or a default amount per cycle with the `max(0, budget − spent)` reserve in Principal |
  | `installments` | allowed or not |

  Combinations are validated: `on_statement_payment` requires a card; `immediate` and
  `on_execute` require a checking account.
- `RecurringTemplate`: section, description, estimated amount, direction; generates one planned
  entry per cycle.

**Operation**

- `Entry`: cycle (from its date), section, date, description, planned amount, settled amount,
  executed flag, statement (card sections), installment `n/m` and plan (if any). An entry affects
  its money account's balance only once **settled**, according to its section's `settlement`.
- `Transfer`: date, from account, to account, amount; one row, `from ≠ to`. Not income or expense.
- `Budget`: a section's budget in one cycle, starting from the section default, editable in that
  cycle.
- `InstallmentPlan`: card purchase, total, count; generates parcels `1/n…n/n`, leftover centavos
  on the first.
- `Statement`: card, closing date, due date, items, paid amount. A card purchase belongs to one
  statement; "move to next statement" changes that link (and the budget it counts against),
  never the purchase date.
- `Adjustment`: an explicit balance correction recorded when closing a cycle whose computed
  balance differs from the bank's.

### Settlement and balances

| Action | Effect on money-account balances |
|---|---|
| Opening balance | the account's opening balance for the fiscal year |
| Execute a Principal item | ± settled amount on its checking account |
| Débito or Combustível entry | − amount on checking, when entered |
| Crédito purchase, parcel, subscription | none until its statement is paid; counts against the open statement's budget at once |
| Pay a statement | settles all its items, in one transaction, into the checking account the card is paid from; the paid amount is recorded on the statement and should equal the items' total (a difference shows when the cycle is closed against the bank and becomes an adjustment) |
| Transfer (e.g. reserve-fund withdrawal) | − on the source, + on the destination, in one row |
| Close a cycle | computed checking balance must equal the bank balance entered, or an adjustment is recorded; the cycle is then locked |

Balance of an account = opening balance + settled entries + transfers + adjustments. It is never
stored as typed data.

### Cycle view (the spreadsheet screen)

Built for one cycle from the fiscal year's sections:

1. **Saldo Transferido**: the previous cycle's closing balance, planned and actual (first cycle:
   opening balance).
2. **Principal**: entries of `principal_rows` sections, with planned and actual columns.
3. **Subsheet totals**: one row per `subsheet` section (planned and actual totals).
4. **Budget reserves**: `max(0, budget − spent)` for each section with a budget, planned column
   only.
5. **Totals and cycle balance**: the Total counts the carried balance as an inflow; the balance is
   `carried + in − out`, planned and actual. The whole balance carries over.

A card section's budget in the current cycle is the **next** cycle's (the open statement), so
purchases made now count against the statement they will be paid in. Inside a subsheet the
budget balance may go negative; in Principal the reserve never does.

### Reports

Totals per section and per item, grouped into inflows and outflows, per cycle and per fiscal
year; balance history per money account. No trial balance or formal income statement.

### Crates and layers

`cargo xtask layers` enforces the layers registered in `xtask/src/layers.rs`. The "`core` crate"
of `gemini.md` is the set of crates up to `engine`. Planned crates are created only when there is
code for them; a new one is registered in `layers.rs` first.

```text
L0  money                built: centavos arithmetic
    time                 built: dates, cycles, fiscal years (on chrono)
L1  model                built: configuration (money accounts, sections, templates), fiscal-year
                         state, operation types (entries, transfers, budgets, installments,
                         statements, adjustments)
L2  planning             planned: recurring instances, installment schedules, budget reserves,
                         open-statement budget
    analytics            built: balances, budget status, cycle totals, reports by section and
                         item, balance history
    reconcile            later: matching statement PDF lines to entries
L4  storage              built: transport, Auth, PostgREST and RPC client, token store
    importers            later: card statement PDF
    exporters            built: tables as a PDF
L5  engine               built: command registry, session over a loaded year, loading it from storage, configuration commands
L6  ui-egui              built: shell, login, Ciclo, Cartão, Configurações
    testkit              planned: synthetic households for tests
app oeconomicae          built: web (wasm32, Trunk) and desktop (for development)
```

Rules:

1. Nothing below L6 depends on `egui`, `eframe`, `winit` or `rfd`, and `ui-egui` depends on
   `storage` only for its tests: the screens reach Supabase through `engine`.
2. Everything up to `engine` builds for `wasm32-unknown-unknown`. Native-only code sits behind
   `cfg(not(target_arch = "wasm32"))`.
3. Network calls go through a transport trait the app injects, so the same code runs natively
   and in the browser. The UI never blocks on the network.

### Engine / UI seam

```rust
impl Session {
    pub fn dispatch(&mut self, id: &str, params: &serde_json::Value) -> Result<serde_json::Value, EngineError>;
    pub fn commands(&self) -> &[CommandSpec];
    // read-only projections: cycle view, budgets, statements, balances, reports…
}
```

Commands that change configuration are enabled only while the fiscal year is `configuring`.
Commands that change entries are refused in a closed cycle. Pure view state (active screen, theme,
font size, form text) lives in `ui-egui/src/state.rs`; the chosen theme and font size are also
kept in the user's Auth profile, not on the device.

### Testing

| Kind | What |
|---|---|
| Unit | Next to the code: centavos arithmetic, cycle contiguity, section attribute combinations, installment split with leftover centavos |
| Balances | Settlement by section attribute; a transfer keeps the total across accounts; closing refuses a mismatch without an adjustment |
| Cycle view | A synthetic household configured like the spreadsheet, whose cycle view matches hand-computed totals |
| Configuration | Frozen while operating; reopened, only what the records do not use changes; a new year copies the previous one; changing it leaves past years unchanged |
| Engine | One integration binary per crate (`tests/it/main.rs`): dispatch commands against a fake store |
| Hostile input | Every command with empty, out-of-range and wrong-type params returns `Err`, never panics |
| Database | RLS, constraints and functions tested against a local Supabase (`supabase start`) |

## Open decisions

None at the moment. Settled decisions are listed in `docs/sheets/gemini.md` › section 5.

## Revision history

- 2026-12-31: `oeconomicae-exporters`: tables as a PDF, for Imprimir in Ciclo.
- 2026-12-30: no Android version: the web app fits the phone.
- 2026-12-29: closing a fiscal year: `year.close`, `Session::open_cycles`.
- 2026-12-30: the backup: `backup.export`, `SupabaseClient::back_up`, the injected `FileSaver`.
- 2026-12-29: the Saúde screen: `health.check`, `Session::service_health`,
  `Clock::now_unix_millis`, `PageProbe`.
- 2026-12-06: records keep their cycle (`Entry.cycle`, `Transfer::cycle`, `Adjustment::cycle`,
  `Statement::cycle`); `balance` through a cycle; `Session::suggested_cycle`; the lead-in is
  gone.
- 2026-12-05: Preferências: `profile.setFontSize`, `FontSize`, the UI's zoom.
- 2026-12-04: G24: `analytics::movements`; Lançar, Contas and Orçamentos; `profile.setTheme`.
- 2026-12-04: reports (G23): `analytics::report`, `balance_history`, the Relatórios screen.
- 2026-12-04: pt-BR text in `money` and `time` (G15); `OeconomicaeApp::show` and the
  `snapshots` example (G16).
- 2026-12-04: household members (G13): sign-up, invitations, the owner's commands, entry
  authorship.
- 2026-12-04: the year boundary (G21): lead-in card purchases, lineage of copied rows, the
  previous year loaded with a configuring copy, carried balances and parcels (`carry.rs`).
- 2026-12-04: the web app: `apps/oeconomicae` builds for `wasm32` too.
- 2026-12-03: Cartão screen (G11); `Session::show_year` for a read-only year (demo, tests).
- 2026-12-03: card statements and installment purchases (G11, engine side).
- 2026-12-03: Ciclo screen (G10); engine readers `entries_in`, `budget_status`, `balance`.
- 2026-12-03: record commands and cycle closing (G10, engine side).
- 2026-12-03: Configurações screen (G19).
- 2026-12-03: configuration commands and the injected `IdSource` (G19, engine side).
- 2026-12-03: row codec and fiscal-year loading (G22).
- 2026-12-03: token refresh and the saved sign-in (G8); the clock also gives the current instant.
- 2026-12-02: non-blocking Supabase client and transport (G9); sign-in is a command.
- 2026-12-02: database migrations and pgTAP tests (G7).
- 2026-12-02: G4 done: injected clock, session holds the loaded fiscal year, demo household.
- 2026-12-02: analytics built (G20); cards name the checking account they are paid from, and
  card entries settle into it.
- 2026-12-02: no double entry: money accounts, configurable sections (per fiscal year, set before
  operation, adjustable yearly), entries, atomic transfers and balance safety rules; accounting
  views removed.
- 2026-12-02: everything on a card posts on statement payment; Crédito envelope of the open
  statement.
- 2026-12-02: open decisions settled: parcels post on statement payment, no spreadsheet import,
  no iOS.
- 2026-12-02: aligned with `docs/sheets/gemini.md`: online only, egui on web and Android, cycles
  instead of months, ledger/planning split, household, cards and statements; dropped local
  persistence, undo history, multi-currency and desktop targets.
- 2026-12-02: split current state from target design.
- 2026-11-16: first version.
