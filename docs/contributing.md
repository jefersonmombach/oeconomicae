# Contributing to Oeconomicae

Rules, safety invariants, architectural boundaries, the "Adding a command" checklist, and PR verification gates. Read [`docs/architecture.md`](architecture.md) and [`docs/development.md`](development.md) alongside this guide.

---

## 1. House Rules & Non-Negotiables

These rules apply across every crate in the workspace. A crate-local rule may be stricter, never weaker.

1. **Never crash.** Non-test code does not panic and contains zero `unsafe`. Every crate root in `crates/` must include:
   ```rust
   #![deny(
       clippy::unwrap_used,
       clippy::expect_used,
       clippy::panic,
       clippy::unimplemented,
       clippy::todo,
       clippy::unreachable
   )]
   ```
   The workspace `Cargo.toml` sets `unsafe_code = "forbid"`, and `clippy.toml` restricts `unwrap`, `expect`, `panic`, and unchecked indexing (`[i]`) exclusively to `#[cfg(test)]` blocks:
   ```toml
   # clippy.toml
   allow-unwrap-in-tests = true
   allow-expect-in-tests = true
   allow-panic-in-tests = true
   allow-indexing-slicing-in-tests = true
   ```
   Return the crate's `Error` type and propagate with `?`. Use `.ok_or(..)?`, `let .. else { return Err(..) }`, or `.unwrap_or*` only where a fallback is mathematically and financially sound (never a fallback that silently alters a balance or drops a split). Every crash or invariant fix must ship with a regression test that failed before the fix.
2. **Input-derived numbers and files are hostile.** Bank OFX statements, CSVs, legacy spreadsheets, and JSON command parameters are untrusted:
   * Use `.get(i)` instead of `[i]` or `[a..b]` for slices/indices derived from files, parameters, or user selections.
   * Slice strings only on valid UTF-8 char boundaries.
   * Use `checked_add`, `checked_sub`, `checked_mul`, and `checked_div` for all monetary amounts, row offsets, and date shifts; guard against division by zero and `NaN`/`Inf` float casts in charting/analytics.
   * Cap allocations sized by external input before allocating (reject absurd row/column counts or multi-gigabyte malformed headers upfront).
   * Bound recursion with explicit depth limits or `HashSet<AccountId>` seen-sets (account trees and category hierarchies can be deep or cyclic in malformed imports).
3. **Zero floating-point money & no currency assumptions.** Monetary amounts use fixed-point `MinorUnits` (`i64`/`i128`) in `oeconomicae-money`. Currency (`CurrencyCode`, decimal scale, rounding mode) is runtime data—never hardcode `BRL` or `USD` or assume 2 decimal places (e.g., `JPY` has 0, `BHD` has 3, crypto/securities lots have up to 8). Multi-currency operations must go through `oeconomicae_money::FxTable` with explicit rate snapshots. Test financial logic across multiple decimal scales (0, 2, 4, 8).
4. **Everything is a command.** Every user-visible mutation or query action is an engine command (`crates/engine/src/*_cmds.rs`, registered in `crates/engine/src/commands.rs`). The desktop GUI, CLI, `--control` socket, and MCP server all dispatch commands by `CommandId`. Only pure window/view state (sidebar width, scroll offset, active theme, zoom) belongs to `ui-egui`.
5. **Clean-room & financial privacy.**
   * Implement formats and calculations from public specifications (OFX 1.x/2.x specs, RFC 4180 CSV, ISO 4217 currency codes, standard double-entry accounting identities, XIRR/TWR math papers) and observed spreadsheet workflows. Check a dependency's license (`MIT` / `Apache-2.0` / `BSD`) before adding it.
   * **Zero real personal financial data in the repository.** Never commit real bank account numbers, CPF/CNPJ/SSN strings, personal names, or unredacted bank statements in tests, fixtures, or PR screenshots. Use synthetic fixtures from `oeconomicae-testkit` or anonymized files in `oeconomicae-corpus`.
   * Third-party and original assets (icons, sample datasets) must be permissively licensed and recorded in `ATTRIBUTION.md` (path, title, author, source, license) in the same commit.
6. **Rust only for native apps.** No handwritten JS/TS, Electron, or webview wrappers in the native desktop binary. Preserve the `wasm32-unknown-unknown` build gate across L0–L5 (`cargo xtask ci`).
7. **Time goes through `oeconomicae-time`.** Do not hand-roll calendar math, leap-year checks, or month-end clamping, and never read `SystemTime::now()` / `Local::now()` directly inside L0–L5 crates. Pass explicit `CivilDate` / `Clock` trait references so tests and forecasts remain 100% deterministic.

---

## 2. Adding a Command (7-Step Checklist)

When adding a new feature, financial operation, or report action, follow this exact checklist:

1. **Pick or register the `CommandId` in `menu_catalog.rs`.**
   Open `crates/ui-egui/src/menu_catalog.rs`. `CATALOG` is a list of 4-tuples: `(menu_path, label, default_shortcut, command_id)`:
   ```rust
   (&["Transactions"], "New Transaction…", Some("Cmd+N"), "transaction.record"),
   (&["Edit"], "Undo", Some("Cmd+Z"), "edit.undo"),
   (&["Account", "Reconcile"], "Auto-Match Statement…", None, "reconcile.statement.autoMatch"),
   ```
   If your command appears in the application menu, use its exact `id` from `CATALOG` and the menu item will light up automatically without writing custom menu UI code. For headless-only or context-only commands without a top-bar menu entry, follow the same `<domain>.<noun>.<verb>` naming convention and leave `menu` empty (`&[]`).

2. **Place the pure logic in the lowest legal crate layer.**
   Never put accounting math, forecasting logic, or reconciliation scoring inside `crates/engine` or `crates/ui-egui`:
   * Currency arithmetic & FX conversion $\rightarrow$ `oeconomicae-money` (L0)
   * Recurrence schedules, fiscal periods & business days $\rightarrow$ `oeconomicae-time` (L0)
   * Ledger mutations & reversible operations $\rightarrow$ `oeconomicae-ops` (L2)
   * Balances, net worth, XIRR/TWR & budget variance $\rightarrow$ `oeconomicae-analytics` (L2)
   * Cashflow projections & Monte Carlo $\rightarrow$ `oeconomicae-forecast` (L2)
   * Statement matching $\rightarrow$ `oeconomicae-reconcile` (L2)
   * Payee/category rules $\rightarrow$ `oeconomicae-autocat` (L2)
   
   Run `cargo xtask layers` immediately after adding any dependency to confirm zero upward or sideways layer violations.

3. **Define the `CommandSpec` in `crates/engine/src/<domain>_cmds.rs`.**
   Every command is a `CommandSpec` record (see `crates/engine/src/commands.rs`):
   ```rust
   pub struct CommandSpec {
       pub id: &'static str,
       pub label: &'static str,
       pub menu: &'static [&'static str],
       pub shortcut: Option<&'static str>,
       pub params: &'static str,
       pub enabled: Enabled, // fn(&Session) -> Result<(), String>
       pub run: Run,         // fn(&mut Session, &Value) -> Result<Value, EngineError>
       pub journal: bool,
   }
   ```
   * **`params` schema string:** Document every parameter's name, type, valid range/enum, and default value in JSON-schema shorthand so `oeconomicae-cli commands --filter`, the MCP server, and auto-generated UI dialogs can inspect it:
     ```rust
     r#"{"accountId":"uuid","amountMinor":-900000000000..900000000000,"currency":"ISO4217=BRL","cleared":bool=false}"#
     ```
   * **`enabled` predicate:** Return `Err("reason".into())` when the command should be greyed out in menus (reuse helpers in `commands.rs` like `has_open_ledger`, `has_active_account`, `is_account_unlocked`).
   * **`run` handler & single history step:** Must record **at most one** undo/redo history entry per invocation (use `Op::Batch` when an action touches multiple transactions, and `coalesce` for rapid interactive edits). If the command changes nothing, record no history step.

4. **Respect account locks, closed fiscal periods, and double-entry invariants.**
   * Calling a mutating command on a **locked/archived account**, a **reconciled (frozen) split**, or a **closed fiscal period** (`LedgerDocument::closed_through_date`) must return a clean `EngineError::AccountLocked` or `EngineError::PeriodClosed` error—never silently mutate locked state. Use the shared guards in `commands.rs` (`check_account_mutable`, `check_splits_unlocked`).
   * Every committed transaction must satisfy $\sum \text{Split}_i.\text{amount} = 0$ and keep the native `.oec` / `.oecdb` format compile-time completeness check green.

5. **Register the module in `commands.rs`.**
   Expose `pub fn specs() -> Vec<CommandSpec>` from `crates/engine/src/<domain>_cmds.rs` and append `v.extend(crate::<domain>_cmds::specs());` to the master registry list in `crates/engine/src/commands.rs`.

6. **Write comprehensive tests (including adversarial inputs and `panic_hunt`).**
   Every new command requires:
   * A behavioral test in `crates/engine/tests/it/`: execute the command $\rightarrow$ verify the resulting account balances and `ViewModels` $\rightarrow$ execute `edit.undo` $\rightarrow$ verify exact restoration of the prior state $\rightarrow$ execute `edit.redo`.
   * A lock/guard test: verify that locked accounts or closed periods reject the mutation with `Err` and leave the ledger untouched.
   * A graceful-failure test: empty JSON `{}` (when required params exist), out-of-range numbers, unknown UUIDs, and wrong parameter types must return `Err`, never panic.
   * Run the adversarial fuzzer across the entire command registry:
     ```bash
     cargo test -p oeconomicae-engine --test panic_hunt -- --ignored
     ```
     `panic_hunt` feeds every registered command adversarial payloads (zeros, `i64::MIN`/`i64::MAX`, negative counts, empty arrays, cyclic account IDs) with a strict 4-second timeout per command to catch panics and infinite loops.

7. **Update command parity and visual snapshots (if applicable).**
   * Run `cargo xtask parity` to compare `menu_catalog.rs` and the spreadsheet migration feature matrix against the live `CommandRegistry`, regenerating `docs/parity-checklist.md`. Never lower `FLOOR` in `crates/ui-egui/src/parity.rs`.
   * For UI changes, use `theme::Tokens` (never hardcode hex colors or rounding radii) and take before/after offscreen screenshots using synthetic demo data:
     ```bash
     cargo run --release -p oeconomicae-ui-egui --example snapshot -- \
       --out /tmp/after.png --size 1440x900 --scale 2 --demo \
       --script '[["ui.menu.invoke", {"id": "reconcile.statement.autoMatch"}]]'
     ```
     Attach before/after PNGs in the PR description—never commit PR evidence screenshots into the git repository (`docs/images/` is strictly for images referenced by permanent documentation).

---

## 3. Verification Gates by Scope

Before opening or updating a pull request, run the verification gates that match the crates you touched:

| What you changed | Required verification commands |
| :--- | :--- |
| **L0–L2 pure logic** (`money`, `time`, `model`, `ops`, `analytics`, `forecast`, `reconcile`, `autocat`) | `cargo test -p <crate>` · `cargo clippy -p <crate> --all-targets -- -D warnings` · `cargo xtask layers` · `cargo xtask wasm` · test across 0/2/4/8 decimal currency scales |
| **Added or modified an engine command** (`engine`) | All of the above + `crates/engine/tests/it/*` (behavior, single-step undo/redo, lock guards, bad params) + `cargo test -p oeconomicae-engine --test panic_hunt -- --ignored` + `cargo xtask parity` (commit updated `docs/parity-checklist.md`) |
| **Touched parsers, storage, or analytics** (`ofx`, `csv-table`, `importers`, `exporters`, `format`, `storage`, `analytics`) | `OECONOMICAE_VERIFY_ORACLE=1 cargo test` + `cargo xtask test-corpus` (run `cargo xtask corpus --all` first if `corpus/` is missing) |
| **Moved a measurable metric** (importer parity, oracle coverage, performance budgets) | `cargo xtask scorecard` (update `scorecard/` or `perf/budgets.toml` and commit the regenerated `docs/scorecard.md`; corpus/parity floors only go up, never down) |
| **Touched hot paths** (partition prefix sums, register table scrolling, bulk CSV/spreadsheet import) | `cargo xtask perf --quick` and record before/after timings in `release` mode |
| **Touched UI** (`ui-egui`) | Offscreen snapshot visual check (`--example snapshot`), verify dark/light `theme::Tokens`, `egui_kittest` headless tests |

---

## 4. Issue, Commit, and PR Conventions

### Issue & Commit Titles
We follow Conventional Commits with explicit crate/domain scopes:
* `feat(analytics): add XIRR calculation for multi-currency asset lots`
* `fix(importers): handle missing closing STMTTRN tags in legacy Bradesco OFX`
* `fix(engine): reconcile.autoMatch records one undo step instead of one per split`
* `perf(viewmodels): skip unchanged YearMonth partitions during register sort`
* `docs(architecture): document dual-verification oracle invariants`

### Pull Request Etiquette & Description
* **One logical task per commit / PR.** Keep refactors separate from behavioral changes.
* **Keep the tree green at every commit.** Append a brief entry to `log/devlog.md` summarizing what landed, measurable numbers (e.g., parity count or benchmark delta), and what remains if a task is multi-part.
* **In your PR description, clearly state:**
  1. The exact git revision (`SHA`) that your test and check outputs apply to.
  2. Which verification gates were run (distinguishing any checks that were skipped/unavailable in your environment from checks that passed or failed).
  3. Before/after offscreen screenshots (using `--demo` synthetic data) if any UI layout or chart rendering changed.
  4. Any genuine open architectural or product decisions that require maintainer input (only when a real design trade-off exists).
* **AI assistance:** If an AI coding agent co-wrote the commit, include the appropriate `Co-Authored-By:` trailer in the commit message and ensure every automated check above was actually executed locally against the final diff.