# Oeconomicae Architecture

Last reviewed: 2026-11-16 · Target: Full-featured Double-Entry Personal Finance Suite

This plan sets out:
* the Cargo workspace and crate boundaries,
* the rules that keep the financial engine independent of the UI and database drivers,
* the interfaces (`Session`, `CommandInvocation`, `ViewModels`) a UI has to implement,
* how the ledger model, double-entry operations, reconciliation, forecasting, and automation fit together.

---

## 1. Goals and principles

* **Engine-first, headless-first.** Every feature is reachable without a GUI: from integration tests, the CLI (`oeconomicae-cli`), and MCP (Model Context Protocol). The GUI is just one client of the engine.
* **Everything is a command.** Each user-visible action has a stable `CommandId` (such as `ledger.transaction.record` or `budget.envelope.allocate`) with typed, serializable parameters. The menu, command palette, keyboard shortcuts, CLI, MCP, and automation rules all dispatch the exact same commands.
* **Data describes the UI; toolkits draw it.** Analytic queries and reports produce structured series and tabular primitives as pure data. Filter, import, and rule dialogs are generated from parameter schemas (`schemars`). A new UI toolkit implements one renderer for each, rather than dozens of bespoke forms.
* **Zero Floating-Point Money.** Floating-point (`f32`/`f64`) is strictly banned for monetary values across the entire workspace. All currency arithmetic uses fixed-point integers (`i64`/`i128` minor units) or exact decimal representations in `oeconomicae-money`, paired with explicit ISO-4217 currency tags and exchange-rate snapshots.
* **Immutable snapshots, copy-on-write ledger partitions.** Ledger transactions are stored in `Arc`-shared chronological partitions (by month/account). Taking a ledger snapshot is $O(\text{partitions})$, which makes undo/redo, background forecasting jobs, autosave, and UI reads cheap and lock-free. Large payloads in `oeconomicae-model` (such as raw imported OFX/PDF blobs or receipt attachments) are `Arc`-shared too, so a snapshot never copies them.
* **Determinism.** Given the same sequence of ledger operations, exchange-rate tables, and explicit clock timestamps, `analytics`, `reconcile`, and `forecast` produce the exact same bit-for-bit output across all platforms, thread counts, and targets (native vs. `wasm32`). Timezone math never reads the host OS clock implicitly.
* **Pure Rust by default.** C/C++ dependencies are allowed only behind Cargo features in I/O-edge crates (for example, optional bundled `libsqlite3-sys` or native OS keychain bindings).

**Goals.** A native, portable (Linux, Windows 64-bit `x86_64` & 32-bit `i686`, and Web via `wasm32-unknown-unknown`), fully open-source personal finance and wealth management system in pure Rust with `egui`/`eframe`, backed by **Supabase** (PostgreSQL database, Auth, and Storage) and local offline caching. No Tauri, Electron, or handwritten JS/TS shells.

---

## 2. Workspace layout

```text
oeconomicae/
├─ README.md                            # Main documentation and setup guide
├─ Cargo.toml                           # [workspace], shared dependencies, profiles, and lints
├─ xtask/                               # cargo xtask: layer checks, corpus runner, scorecard, ci
├─ docs/
│  ├─ architecture.md                   # This document
│  └─ development.md                    # Build, test, CLI, corpora, and debugging guide
├─ crates/
│
│  ── L0: foundation (primitives, standalone parsers, zero workspace deps) ──
│
├─ money/         oeconomicae-money      fixed-point minor units, currency tables, exact FX conversion, formatting
├─ time/          oeconomicae-time       civil dates, fiscal periods, recurrence rules (RRULE), business days
├─ ofx/           oeconomicae-ofx        standalone, zero-workspace-dep parser/writer for OFX/QFX statements
├─ csv-table/     oeconomicae-csv        standalone delimiter/encoding sniffer and tabular schema extractor
│
│  ── L1: document model (pure data structures, no I/O) ──
│
├─ model/         oeconomicae-model      Account, Transaction, Split, Category, Budget, AssetLot, Payee (COW partitions)
│
│  ── L2: operations & algorithms (pure business logic and state mutation) ──
│
├─ ops/           oeconomicae-ops        Command pattern mutations, inverse ops, double-entry validation, undo/redo tree
├─ analytics/     oeconomicae-analytics  net worth, cashflow, IRR/TWR portfolio returns, budget execution, balance sheets
├─ forecast/      oeconomicae-forecast   deterministic Monte Carlo & recurring-schedule cashflow projection engine
├─ reconcile/     oeconomicae-reconcile  fuzzy matching algorithm (clearing bank statement rows against manual splits)
├─ autocat/       oeconomicae-autocat    deterministic rule engine & Bayesian token classifier for payee/category matching
│
│  ── L3: formats & view preparation (serialization, reference verification, UI projections) ──
│
├─ format/        oeconomicae-format     native `.oec` workspace bundle format (manifest + compressed ledger snapshots)
├─ viewmodels/    oeconomicae-viewmodels framework-agnostic tabular views, sorted trees, and damage-tracked state slices
├─ charting/      oeconomicae-charting   transforms `analytics` & `forecast` outputs into plot primitives (lines, bars, sankey)
│
│  ── L4: I/O & external boundaries (persistence, importers, exporters) ──
│
├─ storage/       oeconomicae-storage    StorageBackend trait, Supabase (Auth, PostgREST sync, Storage), SQLite/WAL & OPFS cache
├─ importers/     oeconomicae-importers  maps `ofx`, `csv-table`, QIF, and legacy Excel/ODS spreadsheets into `model` ops
├─ exporters/     oeconomicae-exporters  PDF financial statements, CSV/JSON dumps, and Beancount/Ledger plain-text export
│
│  ── L5: core engine (session runtime, command registry, background jobs) ──
│
├─ engine/        oeconomicae-engine     Session facade, 150+ typed commands, lock-free snapshot publishing, job pool
│
│  ── L6: shells, UI & automation (egui, MCP, testkit) ──
│
├─ ui-egui/       oeconomicae-ui-egui    thin egui desktop/web interface driven strictly by `Session` and `ViewModels`
├─ automation/    oeconomicae-automation JSON-RPC loopback control channel (`--control`) and MCP server implementation
├─ testkit/       oeconomicae-testkit    synthetic ledger generators, double-entry invariant assertions, golden table diffs
└─ apps/
   ├─ oeconomicae/     oeconomicae       native desktop app binary
   ├─ oeconomicae-cli/ oeconomicae-cli   headless runner for batch imports, queries, verification, and MCP stdio server
   └─ oeconomicae-web/ oeconomicae-web   wasm32 browser frontend (IndexedDB / OPFS storage backend)
```

**What exists today.** This layout is the target design. Built so far: `money`, `time`, `ofx`, `csv-table`, `model`, `ops`, `analytics`, `importers` (focused on reading the legacy spreadsheet and basic CSV/OFX), `format`, `storage`, `engine`, `ui-egui`, `testkit`, and the desktop/CLI apps. Not yet split out: `viewmodels` and `charting` currently live inside `ui-egui` and `engine`; `platform` services are trait hooks injected by each app (`ui_egui::Services`); `forecast` and `autocat` are in early prototype stages.

**Crate granularity:** start with the crates above. Split `importers` into `-csv`, `-ofx`, and `-spreadsheet`, or split `analytics` into `-budget`, `-portfolio`, and `-tax` once any module passes about 10k lines, or once compile times hurt. Its internal module boundaries should already follow those lines.

**Naming:** directories are short and packages are prefixed `oeconomicae-`. Standalone format parsers, like `oeconomicae-ofx`, get a neutral, publishable name (such as `ofx-rw`) if we release them to crates.io.

---

## 3. Dependency layering (enforced)

```text
  L6: Apps & Shells        apps/*, ui-egui, automation
                                      │
  L5: Core Engine                   engine
                                      │
  L4: I/O Boundaries       storage, importers, exporters
                                      │
  L3: Formats & View       format, viewmodels, charting
                                      │
  L2: Ops & Algorithms     ops, analytics, forecast, reconcile, autocat
                                      │
  L1: Document Model                model
                                      │
  L0: Foundation           money, time, ofx, csv-table
```

**Rules** (checked by `cargo xtask layers` in CI, which parses `cargo metadata` via `xtask/src/layers.rs`):

1. A crate may depend only on crates in **lower** layers. No cycles and no sideways dependencies, except where explicitly listed in `xtask/src/layers.rs`.
2. **Nothing below L6 may depend on any UI toolkit (`egui`, `eframe`, `winit`, `rfd`) or a concrete `platform` implementation.** Platform services (file dialogs, OS keychain, system clock, clipboard) reach the engine through traits defined in `engine` (injected via `Services` at startup).
3. **`oeconomicae-ofx` and `oeconomicae-csv` depend on no workspace crate.** The raw format $\leftrightarrow$ domain model mapping lives in `importers` (L4). This keeps the parser crates publishable and reusable by other Rust projects.
4. **wasm gate:** every crate in L0–L5 (except feature-gated native database backends in `storage`) must build for `wasm32-unknown-unknown`. CI runs `cargo build -p oeconomicae-engine --target wasm32-unknown-unknown --no-default-features --features web`.
5. **SQLite is optional for `engine`.** Engine features are `sqlite` (default on) and `in-memory`. The `in-memory` builds are what the headless CLI, CI tests, and pure-logic benchmarks use.
6. **C dependencies** (such as bundled `libsqlite3-sys` or platform TLS/crypto) are allowed only behind Cargo features, only in `storage` or `importers`, and never on by default for the `wasm32` target.

---

## 4. The Engine / UI seam (`oeconomicae-engine`)

Keeping the seam between the financial core and the GUI small and data-oriented is what makes the UI replaceable and keeps 100% of user workflows testable without opening a window.

### 4.1 `Session`: commands in, events and view-models out

```rust
// crates/engine/src/lib.rs
pub struct Session {
    /* active ledgers, command registry, background job pool, prefs, injected services */
}

impl Session {
    pub fn new(services: Services) -> Self; // platform traits injected at startup
    pub fn dispatch(&self, ledger: Option<LedgerId>, cmd: CommandInvocation) -> Result<CommandOutcome, EngineError>;
    pub fn registry(&self) -> &CommandRegistry;
    pub fn snapshot(&self, ledger: LedgerId) -> Arc<LedgerDocument>; // lock-free via arc-swap
    pub fn view_models(&self, ledger: LedgerId, query: &ViewQuery) -> ViewModels; // accounts, register, budget table, charts...
}

pub struct CommandInvocation {
    pub id: CommandId,
    pub params: serde_json::Value, // validated against the command's JSON schema before execution
}
```

* Every user-visible mutation or query mode change is registered in `CommandRegistry` with its `CommandId` (e.g., `"transaction.split.add"`, `"reconcile.statement.autoMatch"`), label, menu path, default shortcut, parameter schema, `is_enabled(&LedgerDocument)` predicate, and execution handler.
* **Pure UI state** (window geometry, active dark/light theme tokens, sidebar collapse width, scroll offsets) stays in `ui-egui/src/state.rs`. Everything that affects financial numbers, filter predicates, date ranges, or selection state goes through `Session`.

---

## 5. Document model (`oeconomicae-model`)

* **Double-Entry Core.** Every `Transaction` consists of two or more `Split` entries whose algebraic sum (converted to the ledger's base currency or balanced via explicit FX currency lots) **must equal zero**:
  $$\sum_{i=1}^{n} \text{Split}_i.\text{amount} = 0$$
  Unbalanced transactions cannot be constructed outside of an explicit `UnbalancedDraft` builder type that the engine refuses to commit to the ledger book.
* **Copy-on-Write Time Partitions.** `model::PartitionedLedger` stores transactions in a sparse map from `YearMonth` to `Arc<Vec<Transaction>>`, alongside an `Arc`-shared B-Tree index for account and category lookups. Mutating a transaction in November 2026 calls `Arc::make_mut` only on the `2026-11` partition; all historical partitions remain pointer-identical across snapshots.
* **Generation Counters.** Each account, budget envelope, and monthly partition carries a monotonic `u64` generation counter. These counters feed the `analytics` cache and `viewmodels` diffing so editing a single grocery receipt in the current month only recomputes that month's cashflow and subsequent running balances, leaving prior years cached.
* **Large Payloads.** Raw imported file bytes (original OFX statements, CSV source lines for auditability, PDF receipts) are held in `Arc<[u8]>` or content-addressed blobs behind a `BlobStore` trait so taking an undo snapshot never copies megabytes of data.

---

## 6. Operations and history (`oeconomicae-ops`)

Every state change to a `LedgerDocument` is an `Op`:

* **Reversible by construction.** Applying an `Op` against a document returns `(UpdatedDoc, InverseOp, DamageSet)`. `DamageSet` records which accounts, categories, and `YearMonth` partitions were touched.
* **Batching and Coalescing.** Importing a 2,000-line bank statement or running an auto-categorization pass wraps all individual transaction insertions into a single `Op::Batch`, so pressing `Ctrl+Z` undoes the entire import in one step and restores the exact prior `Arc` partition pointers.
* **Snapshots for readers.** After each committed operation, `engine` publishes a new `Arc<LedgerDocument>` through `arc-swap`. The UI thread, background jobs (Monte Carlo forecasting, portfolio IRR calculation, PDF export), and the SQLite persistence worker read snapshots without locks.
* **History features:** a visual audit history panel, named checkpoints (e.g., `"Before 2026 Tax Adjustments"`), and non-destructive undo/redo across the session.

---

## 7. Analytics, Reconciliation, and Dual Verification (`analytics`, `reconcile`)

* **Incremental Balance Engine (`oeconomicae-analytics`).** Maintains prefix-sum running balances per account and category across `YearMonth` partitions. When partition $M$ changes, only aggregates from $M$ forward are recomputed.
* **Dual Verification Oracle.** In financial software, a bug in incremental caching can silently corrupt a balance sheet. Therefore, `oeconomicae-analytics` implements two evaluators:
  1. **Fast Incremental Evaluator:** uses prefix sums and partition generation caches for sub-millisecond UI updates.
  2. **Naive Reference Oracle:** a stateless, brute-force evaluator that folds every split from the genesis transaction to the target date.
  In debug builds and CI test suites, both run side-by-side and assert exact equality on every balance sheet and budget report.
* **Reconciliation (`oeconomicae-reconcile`).** Uses a deterministic scoring matrix combining exact minor-unit amount matching, date-window decay ($\pm 5$ business days via `oeconomicae-time`), Levenshtein/Jaro-Winkler payee similarity, and FITID deduplication to match imported bank rows against manually entered transactions.

---

## 8. Standalone Parsers & Legacy Migration (`ofx`, `csv-table`, `importers`)

* **Lossless Audit Trail.** When importing from `oeconomicae-ofx` or legacy spreadsheets (`importers::spreadsheet`), unknown tags, bank memo fields, and original row hashes are preserved in `Transaction::source_metadata`. Re-importing the same file is guaranteed to be idempotent (zero duplicate transactions).
* **Spreadsheet Migration Engine.** Because Oeconomicae originated as a complex personal finance spreadsheet, `importers::spreadsheet` provides a declarative mapping schema (YAML/TOML) that translates multi-tab Excel/ODS matrices (monthly columns $\times$ category rows, plus raw transaction tabs) into normalized double-entry `Account` and `Transaction` records, verifying that the final imported account balances match the spreadsheet's summary cells down to the cent.

---

## 9. Native Format, Local Cache & Supabase Sync (`format`, `storage`)

* **Cloud backend (Supabase):**
  1. **Supabase Auth:** Email/password, magic-link, and OAuth user authentication with JWT refresh; session tokens are stored via `SecretStore` (OS keyring on Linux/Windows, browser storage on `wasm32`).
  2. **Supabase PostgreSQL (PostgREST + RLS):** Multi-device ledger sync (`ledgers`, `accounts`, `categories`, `transactions`, `splits`, `budgets`) protected by Row-Level Security per `user_id`, with an offline mutation queue when disconnected.
  3. **Supabase Storage:** Receipt attachments and `.oec` encrypted snapshots stored in private user buckets behind the `BlobStore` trait.
* **Two local persistence modes:**
  1. **Live SQLite Cache (`.oecdb`):** WAL-mode SQLite database managed by `oeconomicae-storage` on Linux and Windows (64-bit/32-bit) for instant local durability and offline work.
  2. **Portable Bundle (`.oec`):** Managed by `oeconomicae-format`. A deterministic, Zstd-compressed archive containing a JSON schema manifest, canonical ledger partitions, and content-addressed attachments (also used with browser OPFS/IndexedDB on `wasm32`).
* **Compile-time completeness check.** `oeconomicae-format` deliberately fails to compile if a struct in `oeconomicae-model` gains a field without being mapped in `crates/format/src/convert.rs` (using exhaustive struct destructuring). Nothing is ever silently dropped when saving or exporting a backup.

---

## 10. Engine Runtime Model

* **Low-latency UI path:** Keyboard/mouse input in register table $\rightarrow$ `Session::dispatch` $\rightarrow$ `ops` applies COW mutation ($< 100\,\mu\text{s}$) $\rightarrow$ `arc-swap` publishes new snapshot + `DamageSet` $\rightarrow$ SQLite worker persists asynchronously on a background channel $\rightarrow$ `viewmodels` refreshes damaged rows for the next frame.
* **Cancellation:** Long-running background jobs (multi-decade Monte Carlo simulations in `forecast`, bulk PDF exports, fuzzy reconciliation across 100k rows) take a `CancelToken` and compute against immutable snapshot $N$.
* **Services injected into `Session`:**
  * `FileSystem` (native OS filesystem / Web File System Access API / in-memory for tests)
  * `SecretStore` (OS Keychain for encrypted database keys / mock in tests)
  * `Clock` (explicit `CivilDate` provider; frozen in tests for deterministic forecasting)
  * `HttpTransport` (abstracted HTTP client for Supabase Auth, PostgREST, and Storage across Linux, Windows 64/32-bit, and `wasm32`)
  * `Clipboard` & `Notifier`

---

## 11. Testing, Quality, and Safety Invariants

* **Non-test code never panics.** No `unwrap()`, `expect()`, `panic!`, `todo!`, or `unreachable!` in production crates. Enforced workspace-wide via `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]`.
* **No `unsafe`.** The workspace sets `unsafe_code = "forbid"` in `Cargo.toml`.
* **Hostile input numbers.** Imported files (CSV, OFX, spreadsheets) are treated as untrusted. All arithmetic on external amounts or indices uses `checked_add` / `checked_sub` / `checked_mul`, returning a structured `MoneyError::Overflow` or `ParseError` rather than wrapping or panicking.

| Layer | What is tested |
| :--- | :--- |
| **Unit** | Per crate; currency math, timezone recurrences, and accounting invariants against hand-computed fixtures |
| **Oracle Parity** | Incremental cached `analytics` vs. brute-force stateless reference oracle on randomized 50k-transaction ledgers |
| **Golden Tables** | `testkit::assert_report_eq(actual, "golden/net_worth_2026.snap")`; updated via `cargo xtask bless` |
| **Importers & Formats** | `.oec` round-trip byte stability, idempotent re-import checks, `cargo-fuzz` on OFX and CSV parsers |
| **Engine** | Command-level replay tests: load fixture $\rightarrow$ dispatch command script $\rightarrow$ assert zero-sum invariant & balances |
| **UI** | Headless `egui_kittest` harness for register entry, budget tables, and keyboard navigation |
| **Perf** | `criterion` benchmarks + CI budget gates (open 100k-split ledger $< 50\,\text{ms}$, incremental month recompute $< 1\,\text{ms}$) |
| **Portability** | CI matrix: Linux `x86_64`, Windows 64-bit (`x86_64`), Windows 32-bit (`i686`), and `wasm32-unknown-unknown` build gate |