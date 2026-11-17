# Oeconomicae Roadmap (Overview)

**Goal:** Transform the personal finance spreadsheet `finanças_2026.xlsx` into an open-source, pure-Rust, double-entry financial application built with `egui`/`eframe`, compiled natively for **Linux**, **Windows (64-bit and 32-bit)**, and the **web (`wasm32-unknown-unknown`)**, backed by **Supabase** (PostgreSQL database, Auth, and Storage).

> Detailed milestone breakdown: [`docs/roadmap.md`](docs/roadmap.md) · Prioritized gaps: [`docs/gaps.md`](docs/gaps.md)

---

## Current Stage

**Stage: M0 — Architecture & Specification**

* Documentation and architectural invariants are being established (`AGENTS.md`, `docs/architecture.md`, `docs/contributing.md`, `docs/development.md`, `docs/ui-design.md`).
* Workspace crates, `xtask` automation, Supabase integration crates, and `egui` UI are planned and ready to be scaffolded.

---

## Target Platforms & Stack

| Dimension | Target |
| :--- | :--- |
| **Language & UI** | Pure Rust + `egui` / `eframe` (no JavaScript/TypeScript, no Electron/Tauri/webview) |
| **Desktop Targets** | Linux (`x86_64`), Windows 64-bit (`x86_64-pc-windows-msvc`), Windows 32-bit (`i686-pc-windows-msvc`) |
| **Web Target** | `wasm32-unknown-unknown` via Trunk + `wasm-bindgen` |
| **Backend & Auth** | **Supabase** — Auth (users/sessions), PostgreSQL/PostgREST (ledger sync & multi-device), Storage (receipts & encrypted backups) |
| **Local / Offline** | Fixed-point `oeconomicae-money`, COW `PartitionedLedger`, local cache (`.oecdb` / `.oec` / OPFS on WASM) |
| **Functional Parity** | 100% of calculations, monthly matrices, accounts, categories, and reports from `finanças_2026.xlsx` |

---

## What's Next

1. **M1 — Workspace & L0/L1 Core:** Initialize Cargo workspace, `clippy.toml`, `xtask/src/layers.rs`, `oeconomicae-money`, `oeconomicae-time`, and `oeconomicae-model`.
2. **M2 — Operations, Analytics & Spreadsheet Migration:** Implement `ops`, `analytics` (with dual-verification oracle), and `importers` to ingest `finanças_2026.xlsx` with exact cent parity.
3. **M3 — Supabase Integration:** Implement Auth, remote PostgreSQL sync, and Storage attachments behind clean L4/L5 traits (working identically on desktop and `wasm32`).
4. **M4 — `egui` Screens & Reports:** Build the core screens (Login, Overview, Register, Budgets, Reports, Reconcile) and verify cross-compilation for Linux, Windows 64/32-bit, and WASM.
