# Oeconomicae UI Design Guide

Design tokens, themes, layout structure, and `egui` widget conventions for **Oeconomicae**.

> **Core rule (`AGENTS.md` / `docs/contributing.md`):** The UI layer (`oeconomicae-ui-egui`) is thin and data-driven. All colors, spacing, and corner radii come from `theme::Tokens`—never hardcode hex colors or pixel magic numbers inside panels. All financial mutations and queries go through `Session::dispatch`.

---

## 1. Design Goals

* **Native desktop feel + browser parity:** Same Rust `egui`/`eframe` codebase across **Linux**, **Windows (x86_64 and x86 32-bit)**, and **WebAssembly (`wasm32-unknown-unknown`)**.
* **Spreadsheet-familiar, ledger-strict:** Users coming from `finanças_2026.xlsx` expect dense, scannable tables, keyboard-first navigation (`Tab`, `Enter`, arrow keys), inline totals, and clear color semantics for inflows, outflows, and pending reconciliation.
* **No visual clutter:** High information density with generous row breathing room, tabular-nums alignment for all monetary columns, and explicit status badges for sync/auth state (Supabase online vs. offline queue).

---

## 2. Theme & `theme::Tokens`

All visual primitives are defined in `crates/ui-egui/src/theme.rs` via `Tokens` for both **Dark** and **Light** modes:

| Token Group | Purpose | Notes |
| :--- | :--- | :--- |
| `surface.{bg, panel, card, elevated, hover, selected}` | Background hierarchy | Subtle contrast steps between window chrome, sidebar, and active register rows |
| `text.{primary, secondary, muted, inverse}` | Typography hierarchy | Muted for secondary metadata (FITID, timestamps, memos) |
| `semantic.{income, expense, transfer, warning, danger, reconciled}` | Financial state | Never rely on color alone: pair with `+`/`-` signs or status icons |
| `border.{subtle, strong, focus}` | Separators & focus rings | Keyboard focus ring must be clearly visible for fast data entry |
| `metrics.{row_height, sidebar_width, radius_sm, radius_md, spacing_*}` | Layout & density | Compact (`24px` row) and Comfortable (`30px` row) presets |

* **Number formatting:** Monetary amounts always render right-aligned with fixed decimal precision per `CurrencyCode` (via `oeconomicae-money`), using a monospace or tabular-numeral font feature so decimal separators line up vertically.

---

## 3. Application Shell & Screen Map

The main window uses a persistent navigation shell + central workspace + optional inspector/status bar:

```text
+-----------------------------------------------------------------------+
| Menu / Command Bar   [Ledger v]   [Sync: Supabase ●]   [User / Auth]  |
+----------------+------------------------------------------------------+
| Sidebar        | Central Workspace (Active Screen / Tab)              |
| - Overview     |                                                      |
| - Accounts     |  e.g. Transaction Register / Budget Grid /           |
|   - Checking   |       Cashflow & Net Worth Reports /                 |
|   - Credit     |       Reconciliation Split View /                    |
|   - Savings    |       Import & Spreadsheet Migration Wizard          |
| - Categories   |                                                      |
| - Budgets      |                                                      |
| - Reports      |                                                      |
| - Reconcile    |                                                      |
| - Settings     |                                                      |
+----------------+------------------------------------------------------+
| Status Bar: Filtered sum | Selected rows sum | Last Supabase sync     |
+-----------------------------------------------------------------------+
```

### Core Screens

1. **Auth & Workspace Picker (Supabase Auth):**
   * Email/password or magic-link / OAuth sign-in screen (with offline/local-only mode clearly separated).
   * Ledger selector when the user has multiple workspaces/books synced via Supabase.
2. **Overview (Dashboard):**
   * Net worth summary cards, monthly income vs. expense KPIs, upcoming scheduled bills, and budget-burn progress bars.
3. **Transaction Register:**
   * Virtualized table (`egui_extras::TableBuilder`) capable of 120 Hz scrolling over 100k+ splits via `oeconomicae-viewmodels`.
   * Inline quick-entry bar, multi-split editor drawer, attachment preview (receipts stored in Supabase Storage), and bulk actions (categorize, clear/reconcile, delete).
4. **Budgets (Monthly Matrix):**
   * Mirrors the monthly category matrix of `finanças_2026.xlsx`: categories as rows, months as columns, budgeted vs. actual vs. variance cells with drill-down to underlying transactions.
5. **Reports & Charts:**
   * Cashflow, Net Worth over time, Expense Breakdown, and Portfolio/Goal progress rendered from `oeconomicae-charting` primitives (`egui_plot`).
   * Export triggers for PDF, CSV, and JSON.
6. **Reconciliation:**
   * Side-by-side comparison of imported OFX/CSV bank lines vs. ledger transactions with confidence badges from `oeconomicae-reconcile`.
7. **Import & Migration:**
   * Guided wizard for `.xlsx` (`finanças_2026.xlsx`), `.ofx`, and `.csv` with column/category mapping preview and zero-cent balance verification before commit.

---

## 4. Platform & Responsive Considerations

* **Linux & Windows (64-bit / 32-bit):** Native menu bar integration or clean in-window menu bar, HiDPI scaling (`pixels_per_point`), native file dialogs (`rfd`), and system keychain integration for session tokens where available.
* **WebAssembly (`wasm32-unknown-unknown`):**
  * File open/save uses browser File System / upload-download prompts through the `FileSystem` service trait.
  * Responsive layout collapses the sidebar into a drawer below narrow viewport widths (`< 800px`).
  * Session tokens and offline cache use browser storage (`IndexedDB` / `OPFS` / `localStorage` as appropriate).

---

## 5. Visual Verification

UI changes should be checked visually in both **Dark** and **Light** themes using the offscreen snapshot harness (synthetic `--demo` data only—never real personal financial data):

```bash
cargo run -p oeconomicae-ui-egui --example snapshot -- --out /tmp/preview.png --size 1440x900 --demo
```
