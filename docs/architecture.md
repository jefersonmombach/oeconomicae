# Oeconomicae Architecture

Oeconomicae is a personal financial management system designed with an **engine-first, headless-first** philosophy. Moving away from a fragile spreadsheet paradigm, it treats your financial history as a deterministic, auditable, and strictly-typed ledger that can be driven by a desktop UI, a web app (WASM), or a headless CLI.

---

## 1. Design Principles

1. **Engine-first, Headless-first:** Every financial calculation, import routine, and state mutation works without a screen or a live database connection. The UI is strictly a skin over the core engine.
2. **Zero Floating-Point Money:** Floating-point (`f32`/`f64`) is strictly banned for monetary values. All currency arithmetic uses fixed-point integers (cents/minor units) or exact decimal representations in `oeconomicae-money`.
3. **Double-Entry & Event-Sourced:** Money never appears or disappears; it moves between accounts. Every mutation to the ledger goes through an explicit operation (`ops`), giving us a full audit log and clean Undo/Redo capabilities out of the box.
4. **Deterministic Core:** Given the same set of ledger operations and time bounds, `analytics` and `forecast` must produce the exact same output on every platform, independent of local machine timezones or OS specifics.

---

## 2. Workspace Layout

```text
oeconomicae/
├─ README.md                            # Main documentation and setup guide
├─ Cargo.toml                           # [workspace], shared dependencies and lints
├─ docs/
│  └─ architecture.md                   # This document
├─ crates/
│
│  ── L0: foundation (primitives and base utilities, zero external domain deps) ──
│
├─ money/         oeconomicae-money      safe financial math (minor units/integers), currency conversion, formatting
├─ time/          oeconomicae-time       date manipulation, timezones, recurrence rules, and business days
├─ ofx/           oeconomicae-ofx        standalone, zero-workspace-dep parser for OFX bank statements
│
│  ── L1: document (pure data models and state mutation) ──
│
├─ model/         oeconomicae-model      core structures: Account, Transaction, Category, Budget (double-entry)
├─ ops/           oeconomicae-ops        command pattern mutations, reversible operations, audit log, undo/redo
│
│  ── L2: algorithms (heavy business logic and pure calculations) ──
│
├─ analytics/     oeconomicae-analytics  net worth calculation, budget execution, cashflow and balance sheets
├─ forecast/      oeconomicae-forecast   future balance projection engine based on recurring bills and averages
├─ reconcile/     oeconomicae-reconcile  reconciliation algorithm (auto-matching bank statements to manual inputs)
│
│  ── L3: I/O & intelligence (persistence, external boundaries, and automation) ──
│
├─ storage/       oeconomicae-storage    database adapters (SQLite/Postgres), SQL queries, and repository traits
├─ importers/     oeconomicae-importers  adapters translating raw CSV, OFX, QIF, and legacy spreadsheets into `model`
├─ exporters/     oeconomicae-exporters  PDF report generation, encrypted backups, and JSON/CSV dumps
├─ autocat/       oeconomicae-autocat    rules engine and heuristics for auto-categorizing transactions by payee
├─ triggers/      oeconomicae-triggers   budget threshold evaluators and bill due-date alert generators
│
│  ── L4: rendering / view (UI data preparation, framework-agnostic) ──
│
├─ viewmodels/    oeconomicae-viewmodels aggregation and transformation of pure `model` data for screen consumption
├─ charting/      oeconomicae-charting   converts `analytics` outputs into ready-to-plot series (line, bar, pie)
│
│  ── L5: engine & apps (wiring, runtime, and user interfaces) ──
│
├─ engine/        oeconomicae-engine     high-level facade uniting ops, storage, and viewmodels for the frontend
└─ apps/
   ├─ desktop/    oeconomicae-desktop    main GUI application (Tauri / egui / native)
   └─ cli/        oeconomicae-cli        headless runner for batch imports, automated backups, and quick queries
```

**What exists today.** This layout is the target design. Built so far: `money`, `time`, `model`, `ops`, `importers` (focused on reading the legacy spreadsheet), and the main app. Not yet split out: `viewmodels` and `charting` currently live inside the UI layer; `storage` logic is still coupled to the app. `autocat`, `reconcile`, and `forecast` are not started.

**Crate granularity:** start with the crates above. Split `importers` into `-csv`, `-ofx`, and `-spreadsheet`, or split `analytics` into `-budget` and `-networth` once any module passes about 10k lines, or once compile times hurt. Its internal module boundaries should already follow those lines.

**Naming:** directories are short and packages are prefixed `oeconomicae-`. Standalone format parsers, like `oeconomicae-ofx`, get a neutral, publishable name (such as `ofx-rw`) if we release them to crates.io in the future.

---

## 3. Dependency Layering (Enforced)

To guarantee the financial engine remains completely independent of the UI and the database implementation, we enforce a strict, one-way dependency graph:

```text
  [ L5: Apps (Desktop / Web / CLI) ]
                  │
                  ▼
  [ L4: View (viewmodels, charting) ]
          │               │
          ▼               ▼
  [ L3: I/O & Int. ]   [ L2: Algorithms (analytics, forecast, reconcile) ]
          │               │
          └──────┐ ┌──────┘
                 ▼ ▼
        [ L1: Document (model, ops) ]
                  │
                  ▼
        [ L0: Foundation (money, time) ]
```

**Rules** (checked by `cargo xtask layers` in CI, which parses `cargo metadata`):

1. A crate may depend only on crates in **lower** layers. No cycles and no sideways dependencies, except where explicitly listed.
2. **Nothing below L5 may depend on any UI toolkit, web framework, or a concrete `platform` implementation.** Platform services (like database connections, OS keychain, or file dialogs) reach the engine through traits defined in the core layers, and are injected at startup.
3. **`oeconomicae-ofx` (and other standalone parsers) depends on no workspace crate.** The raw format $\leftrightarrow$ domain model mapping lives in `importers`. This keeps the parser crates publishable and reusable by other projects. The same holds for every standalone utility crate.
4. **wasm gate:** every crate from L0 to L4 (except feature-gated native database backends in `storage`) must build for `wasm32-unknown-unknown`. CI runs `cargo build -p oeconomicae-engine --target wasm32-unknown-unknown --no-default-features --features web`.
5. **Database is optional for the core.** `oeconomicae-engine` features include `sqlite` (default on) and `in-memory`. The `in-memory` builds are what the headless CLI, CI tests, and pure-logic benchmarks use to run blazingly fast without disk I/O overhead.
6. **Native/C dependencies** (like SQLite C bindings or OpenSSL) are only permitted behind feature flags, restricted strictly to `storage` or `importers`, and never enabled by default for the web/wasm target.

---

## 4. Data & Execution Flow

How a user action (e.g., importing a bank statement or adding an expense) flows through the layers:

1. **Input / Trigger:** The user clicks "Add Transaction" in the UI (L5) or runs `oeconomicae-cli import statement.ofx`.
2. **Command Creation:** The action is translated into an explicit operation in `ops` (L1), such as `Op::RecordTransaction(...)` or a batch from `importers` (L3) mapped via `autocat` (L3).
3. **Validation & State Update:** `ops` validates double-entry invariants using `money` (L0) and applies the mutation to the in-memory `model` (L1), generating an inverse operation for the Undo stack.
4. **Persistence:** `engine` (L5) dispatches the committed operation to the active `storage` backend (L3) to persist the state asynchronously or within a SQL transaction.
5. **Derived Computation:** Dirty flags trigger `analytics` and `forecast` (L2) to recalculate affected monthly budgets and account balances.
6. **View Projection:** `viewmodels` and `charting` (L4) transform the updated balances and analytics into UI-ready structs and chart series, notifying the frontend (L5) to re-render.