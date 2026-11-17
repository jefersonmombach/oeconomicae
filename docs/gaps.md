# Oeconomicae Gaps & Priorities

Ranked list of technical and functional gaps between the current repository state and a production-ready **Oeconomicae** release (Linux, Windows 64/32-bit, WASM, Supabase, and `finanças_2026.xlsx` parity).

---

## P0 — Foundation & Build Matrix

1. **Workspace scaffolding:** Root `Cargo.toml`, `clippy.toml`, `rust-toolchain.toml`, and `xtask` (`layers`, `wasm`, `ci`) do not exist yet.
2. **32-bit Windows & WASM compatibility constraints:**
   * All crates in L0–L5 must avoid 64-bit-only assumptions (`usize` for money/indices, native-only SQLite in WASM, blocking OS threads on `wasm32`).
   * Verify `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, `i686-pc-windows-msvc`, and `wasm32-unknown-unknown` early in CI.

## P1 — Financial Core & Spreadsheet Parity

3. **Monetary & Calendar Primitives (`money`, `time`):** Fixed-point `MinorUnits` (`i64`/`i128`), currency scaling, FX snapshots, and `chrono`-backed `CivilDate` / recurrence rules.
4. **Double-Entry Model & Undoable Ops (`model`, `ops`):** `PartitionedLedger` with zero-sum split validation and single-step `Op::Batch` undo/redo.
5. **Analytics & Reference Oracle (`analytics`):** Prefix-sum incremental balances verified against the stateless reference oracle (`OECONOMICAE_VERIFY_ORACLE=1`).
6. **`finanças_2026.xlsx` Migration (`importers`):** Declarative mapping and automated cent-exact balance verification against the original spreadsheet.

## P2 — Supabase Integration (DB, Auth, Storage)

7. **Supabase Auth:** Sign-in, sign-up, token refresh, and secure local session persistence (OS keyring on desktop, browser storage on WASM).
8. **Supabase Database Sync:** Schema/RLS design for ledgers, accounts, categories, transactions, splits, and budgets; conflict handling and offline-first sync queue.
9. **Supabase Storage:** Upload/download of receipt attachments and `.oec` backups with content-addressed hashing (`BlobStore` trait).

## P3 — UI, Reports & Automation

10. **`egui` Screens (`ui-egui`):** Auth view, Dashboard, virtualized Transaction Register, Budget Matrix, Reports/Charts (`egui_plot`), and Reconciliation view.
11. **Exporters & Reporting (`exporters`):** PDF/CSV/JSON financial statements.
12. **CLI, Control Channel & Testing (`oeconomicae-cli`, `testkit`, `panic_hunt`):** Headless command execution, golden table tests, and adversarial command fuzzing.
