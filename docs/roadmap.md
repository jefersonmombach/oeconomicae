# Oeconomicae Detailed Roadmap

Milestones from initial workspace scaffolding to multi-platform release (**Linux**, **Windows 64/32-bit**, **WASM**) with **Supabase** backend and full `finanças_2026.xlsx` parity.

---

## Milestones

| Milestone | Scope | Status |
| :--- | :--- | :--- |
| **M0: Specs & Docs** | `AGENTS.md`, `architecture.md`, `contributing.md`, `development.md`, `ui-design.md`, `ROADMAP.md`, `gaps.md` | **In progress** |
| **M1: Workspace & L0–L1** | Cargo workspace, `unsafe_code = "forbid"`, `clippy.toml`, `xtask layers`, `money`, `time`, `model` | Planned |
| **M2: Engine Core (L2–L5)** | `ops` (undo/redo), `analytics` (prefix-sum + naive oracle), `reconcile`, `forecast`, `engine` (`Session` + `CommandRegistry`) | Planned |
| **M3: Spreadsheet & Bank Importers** | `ofx`, `csv-table`, `importers` (declarative mapping for `finanças_2026.xlsx` with exact balance verification) | Planned |
| **M4: Supabase Backend (L4)** | Supabase Auth (sign-in/refresh/session), PostgREST/Postgres sync, Supabase Storage (receipts/attachments), offline queue | Planned |
| **M5: `egui` UI & Screens (L6)** | `ui-egui` shell, `theme::Tokens`, Auth screen, Dashboard, Transaction Register, Budget Matrix, Reports/Charts | Planned |
| **M6: Exporters & CLI** | `exporters` (PDF, CSV, JSON, Beancount), `oeconomicae-cli` headless commands, `--control` & MCP automation | Planned |
| **M7: Cross-Platform & WASM** | CI matrix for Linux, Windows 64-bit (`x86_64`), Windows 32-bit (`i686`), and `wasm32-unknown-unknown` (Trunk) | Planned |
| **M8: Hardening & Release** | `panic_hunt` fuzzing, corpus tests, performance budgets, installers and web bundle (`oeconomicae-web-boot`) | Planned |

---

## Current Focus (M0 → M1)

1. Finalize documentation alignment and inspect `finanças_2026.xlsx` structure (tabs, accounts, categories, formulas, monthly summaries) to define the migration schema.
2. Scaffold root `Cargo.toml`, `clippy.toml`, `rust-toolchain.toml`, and `xtask` (`layers`, `ci`, `wasm`).
3. Ensure all planned crates respect 32-bit pointer/target constraints (`i686-pc-windows-msvc` and `wasm32-unknown-unknown`):
   * Use explicit `i64`/`i128` for monetary minor units (never `isize`/`usize` for money or file offsets).
   * Keep HTTP/TLS and async runtimes compatible with both native targets and `wasm32` (`reqwest` / `ehttp` or platform-abstracted transport for Supabase).
