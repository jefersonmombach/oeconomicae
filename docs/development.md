# Oeconomicae Development Guide

Build, test, run, drive the app programmatically, manage test corpora, and debug financial invariants.

---

## 1. Quick start & Build profiles

### System prerequisites

* **Rust:** stable toolchain (pinned in `rust-toolchain.toml`), plus the `wasm32-unknown-unknown` target if working on web compatibility.
* **Linux:** requires standard windowing and audio/input headers for `egui`/`winit`:
  ```bash
  sudo apt install pkg-config libxkbcommon-dev libwayland-dev libx11-dev libegl1-mesa-dev
  ```
* **macOS / Windows:** no external system libraries required; SQLite is compiled from source behind the `bundled-sqlite` feature when needed.

### Build profiles (`Cargo.toml`)

Heavy spreadsheet parsing, compression (`zstd`), and large-ledger analytics are noticeably slow at `opt-level = 0`. Therefore, the workspace `Cargo.toml` compiles all third-party dependencies at `opt-level = 2` and workspace crates at `opt-level = 1` even in debug mode:

```toml
[profile.dev]
opt-level = 1

[profile.dev.package."*"]
opt-level = 2
```

* Use plain `cargo build` / `cargo test` for fast iterative compile times.
* Use `--release` when importing multi-megabyte legacy spreadsheets, benchmarking 100k+ transaction ledgers, or testing smooth 120 Hz scrolling in the UI.

### Running the applications

```bash
# Launch the native desktop GUI
cargo run -p oeconomicae

# Launch with an in-memory sandbox ledger seeded with sample data
cargo run -p oeconomicae -- --demo

# Run the headless CLI
cargo run -p oeconomicae-cli -- --help
```

---

## 2. `cargo xtask` automation

All workspace hygiene, architectural layer verification, test corpora management, and CI checks are driven through `cargo xtask`:

```bash
# Run the full pre-commit CI gate (fmt + clippy + unit tests + layer check + wasm build)
cargo xtask ci

# Verify strict L0..L6 crate dependency layering (parses cargo metadata via xtask/src/layers.rs)
cargo xtask layers

# Regenerate golden snapshot tables after an intentional analytics/report format change
cargo xtask bless

# Fetch and SHA-256 verify real-world anonymized bank & spreadsheet test corpora
cargo xtask corpus --all

# Run the full opt-in corpus test suite (OFX, CSV, legacy spreadsheets)
cargo xtask test-corpus

# Generate docs/scorecard.md (performance budget numbers, importer parity, and coverage)
cargo xtask scorecard

# Print or bump the workspace semantic version in Cargo.toml and Cargo.lock
cargo xtask version
cargo xtask version set 0.2.0
```

> **Rule:** When adding a new crate to `crates/`, you **must** register its layer (L0–L6) in `xtask/src/layers.rs`, and include `[lints] workspace = true` in its `Cargo.toml`.

---

## 3. Headless CLI (`oeconomicae-cli`)

`apps/oeconomicae-cli` builds the `oeconomicae-cli` binary (also accessible via the desktop binary by passing `--cli`). Because Oeconomicae is **engine-first**, every import, migration, report, and audit operation can be executed from the terminal without starting a display server:

```bash
# Migrate your legacy spreadsheet into a new native Oeconomicae ledger
cargo run -p oeconomicae-cli -- migrate \
  --input ~/finances/planilha_2020_2026.xlsx \
  --mapping config/legacy_spreadsheet_map.toml \
  --out ~/finances/personal.oecdb

# Import a bank statement (OFX or CSV) with automatic categorization and reconciliation
cargo run -p oeconomicae-cli -- import ~/Downloads/nubank_2026_11.ofx \
  --ledger ~/finances/personal.oecdb \
  --autocat \
  --reconcile

# Print a ledger summary and verify double-entry zero-sum invariants (JSON or table output)
cargo run -p oeconomicae-cli -- audit ~/finances/personal.oecdb --format json

# Run an analytical report headlessly (net-worth, cashflow, budget-vs-actual)
cargo run -p oeconomicae-cli -- report cashflow \
  --ledger ~/finances/personal.oecdb \
  --period 2026-01..2026-11

# Convert between live SQLite database (.oecdb), portable archive (.oec), and Beancount text
cargo run -p oeconomicae-cli -- convert personal.oecdb backup_2026.oec
```

---

## 4. Driving the app programmatically (`--control` and MCP)

Automated scripts, integration tests, and AI coding agents can inspect and drive Oeconomicae either headlessly or by attaching to a running desktop window.

### 4.1 MCP Server (Model Context Protocol)

* **Headless session (for tests and scripts):**
  ```bash
  oeconomicae-cli mcp --headless
  ```
  Starts an isolated MCP server over `stdio` backed by an in-memory or specified ledger file, exposing all 150+ engine commands (`ledger.transaction.record`, `analytics.netWorth.query`, `reconcile.run`, etc.) as structured tools.
* **Environment isolation in tests:** Tests that spawn the CLI or MCP server must pass isolated directories so they never touch the developer's real financial data:
  * `OECONOMICAE_CONFIG_DIR`
  * `OECONOMICAE_DATA_DIR`
  * `OECONOMICAE_FLAGS_FILE`

### 4.2 Loopback Control Channel (`--control`)

To inspect UI state, simulate keyboard/pointer entry in the transaction register, or take deterministic offscreen screenshots of financial charts:

```bash
# 1. Start the desktop app with the loopback JSON-RPC control socket enabled
cargo run -p oeconomicae -- --control

# 2. From another terminal, dispatch a command or capture a panel screenshot
cargo run -p oeconomicae-cli -- control dispatch ledger.transaction.record '{"amount_minor": -4590, "currency": "BRL", "payee": "Mercado"}'
cargo run -p oeconomicae-cli -- control screenshot --panel budget-overview --out /tmp/budget.png
```

Every new UI panel in `oeconomicae-ui-egui` should be verified with the offscreen snapshot tool to ensure layout stability across themes.

---

## 5. Test corpora (`corpus/`)

Financial parsers fail on real-world edge cases: broken bank OFX headers (missing SGML closing tags, mixed `UTF-8`/`ISO-8859-1` encodings in Brazilian banks), malformed CSV date formats, and complex multi-year spreadsheet formulas.

* Real-file test oracles live in `corpus/` (gitignored, never committed directly to the main code repo).
* They are fetched at pinned commits and verified by SHA-256 checksums via:
  ```bash
  cargo xtask corpus --all
  ```
* Pins and SHA-256 digests live in `xtask/src/corpus_pins.rs`. They include:
  * **`oeconomicae-corpus`:** sanitized, real-world OFX/CSV statements from major banks (Itaú, Nubank, Bradesco, Banco do Brasil, Chase, Wise) and anonymized legacy spreadsheets with known ground-truth account balances.
  * **Upstream public sets:** open-source OFX/QIF test suites and CSV encoding torture tests.
* **Running corpus tests:** Plain `cargo test` skips them for speed. Enable the `corpus` feature or use `xtask`:
  ```bash
  cargo xtask test-corpus
  ```
  When the `corpus` Cargo feature is enabled, a missing `corpus/` directory intentionally fails the test with `"run cargo xtask corpus --all"`. CI always runs `test-corpus` (cached by pin hash).

---

## 6. WebAssembly (`wasm32`) build

Every crate from L0 to L5 compiles to `wasm32-unknown-unknown` without native C dependencies:

```bash
# Verify the engine compiles cleanly for the web target (same command run by CI)
cargo build -p oeconomicae-engine --target wasm32-unknown-unknown --no-default-features --features web

# Serve the browser app locally via Trunk (uses IndexedDB / OPFS for local storage)
cd apps/oeconomicae-web
trunk serve --release
```

* **No native SQLite in WASM:** The `web` feature swaps the native SQLite driver in `oeconomicae-storage` for the pure-Rust `.oec` snapshot store backed by the browser's Origin Private File System (OPFS), keeping 100% of data offline on the user's machine.

---

## 7. Debugging & Environment variables

When diagnosing balance discrepancies, slow queries, or persistence issues, use these environment variables:

| Variable | Effect |
| :--- | :--- |
| `OECONOMICAE_VERIFY_ORACLE=1` | Runs the stateless brute-force reference oracle in `oeconomicae-analytics` after **every** committed `Op` and asserts 100% parity against the incremental prefix-sum cache. Panics immediately in dev builds if a single cent diverges. |
| `OECONOMICAE_ANALYTICS_NOCACHE=1` | Bypasses the partition generation cache in `analytics` and `viewmodels`, forcing a full recomputation on every frame (useful for isolating stale-cache UI bugs). |
| `OECONOMICAE_SQL_TRACE=1` | Logs all SQLite queries, WAL checkpoints, and execution durations in `oeconomicae-storage` to `stderr`. |
| `OECONOMICAE_IN_MEMORY=1` | Forces the desktop app to copy the opened `.oecdb` ledger into RAM and disable disk writes, allowing safe experimentation on real personal data without modifying the file. |
| `OECONOMICAE_STRICT_IMPORT=1` | Turns non-fatal importer warnings (e.g., unmapped spreadsheet columns or unrecognized OFX tags) into hard errors with byte/cell offsets. |
| `RUST_LOG=oeconomicae_engine=debug,oeconomicae_ops=trace` | Standard `tracing` filter for inspecting command dispatches, `DamageSet` propagation, and undo stack transitions. |

### Crash recovery & Safety net

While non-test code forbids `unwrap()` and `panic!`, the application shell wraps every command dispatch (`Session::dispatch`) and file import/export in `std::panic::catch_unwind`. If a bug ever triggers an unexpected panic:
1. The panic is caught at the engine boundary and converted into an `EngineError::InternalInvariantFault`.
2. Because mutations happen on copy-on-write `Arc` partitions before publishing to `arc-swap`, the active in-memory `LedgerDocument` remains untouched at its pre-command snapshot.
3. The app logs the failing `CommandInvocation` JSON payload (with personal payee strings redacted if configured) so you can turn it directly into a regression test in `crates/engine/tests/`.