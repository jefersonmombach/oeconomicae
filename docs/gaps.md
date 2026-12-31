# Gaps

Last reviewed: 2026-12-05

What stands between the code today and the app described in `docs/sheets/gemini.md`, ranked. Pick
from the top. Each entry says where the gap is and what "done" means. When you close one, mark it
done with the date and add a line to the revision history.

## P0: foundation

### G1. Command registry — done 2026-12-02
`crates/engine/src/commands.rs`: `CommandSpec`, `registry()`, `Session::dispatch(id, params)` and
`check_enabled`; `auth.signOut` in `auth_cmds.rs`; the UI's sign-out dispatches through it; hostile
params test in `crates/engine/tests/it/commands.rs`. Sign-in still bypasses the registry because it
runs on a background thread; it moves with G9. Was: a `CommandSpec` registry (id, label, menu, shortcut, params schema, `enabled`, `run`) as in
`docs/contributing.md` › Adding a command, the UI dispatching through it, and a test that every
command returns `Err`, not a panic, for empty and wrong-type params.

### G2. Domain model — done 2026-12-02
`crates/model`: typed ids, configuration and its validation, `FiscalYearBook` (states, frozen
configuration, copy to next year, entry/transfer checks) and the operation types, tested in
`crates/model/tests/it/` with a synthetic household configured like the spreadsheet. Balance
computation moved to G20. Was: `model` held double-entry types (`Account`, `AccountKind`, `Split`, `Transaction`), which the
design no longer uses. Done: they are replaced by the types in `docs/architecture.md` › Domain
model (household, fiscal year, cycle, money account, section with its attributes, recurring
template, entry, transfer, budget, installment plan, statement, adjustment) with their rules
tested: cycles contiguous, section attribute combinations valid, configuration frozen while the
year operates, transfers with source different from
destination, installments summing to the total with leftover centavos on the first.

### G3. Calendar math is hand-written — done 2026-12-02
`CivilDate` wraps `chrono::NaiveDate` (without the `clock` feature); `Cycle` and `FiscalYear` added,
with gaps and overlaps rejected. Was: `crates/time/src/lib.rs` implemented leap years and month lengths itself. Done:
`oeconomicae-time` wraps `chrono` and adds `Cycle` and `FiscalYear`, checked with
`cargo xtask wasm`.

### G4. Engine hardcodes data and has non-terminating fallbacks — done 2026-12-02
`Session::new(clock, config)` starts empty; `load_demo` loads a synthetic household whose year holds
today; the app injects `LocalClock`; the recursive fallbacks are gone. Loading real data waits for
G7. Was: `Session::with_supabase_config` created two demo accounts and fixes the period to 2026-11.
`unreachable_fallback_currency` and `fallback_period` call themselves if construction fails, which
would overflow the stack instead of returning an error. Done: data comes from storage (or a demo
constructor used by tests), the current date from an injected clock, and the fallbacks are
replaced by `#[allow(clippy::expect_used)]` on the literal or by an error.

### G5. No CI — done 2026-12-04
`.github/workflows/ci.yml` runs on every push to `main` and every pull request: `cargo xtask ci`
and `cargo xtask wasm` (toolchain, components and the wasm target from `rust-toolchain.toml`), and
a database job that starts only Supabase's Postgres with the migrations, then `supabase test db`
and `supabase db lint --fail-on error`. Actions are pinned by commit; no secret is used and
nothing reaches the live project. The database job's commands were run locally; the workflow
itself first runs on GitHub after the push.

### G6. `cargo xtask wasm` fails on the desktop binary — done 2026-12-04
`apps/oeconomicae` now builds for both the desktop and the web (G14), so `cargo xtask wasm` checks
the whole workspace, the app included, and passes. Desktop-only code (`run_native`, the settings
file, the window) is in `src/desktop.rs`, compiled only off `wasm32`.

### G20. Balances and the cycle view's numbers — done 2026-12-02
`crates/analytics` (`balance`, `budget_status`, `entry_cycle`, `budget_cycle_for`,
`cycle_totals`), tested in `crates/analytics/tests/it/` against hand-computed totals of a synthetic
household. Cards now name the checking account they are paid from (`AccountKind::Card::paid_from`).
Was: an `analytics` crate (registered in `xtask/src/layers.rs`) that computes, from a
`FiscalYearBook` and its records, each money account's balance (opening + settled entries +
transfers + adjustments, never typed), budget reserves `max(0, budget − spent)`, the open
statement's budget, and the cycle view's totals; tested so that the synthetic household reproduces
the spreadsheet's totals by hand, unsettled entries never change a balance and a transfer keeps the
sum across accounts.

## P1: Supabase

### G7. Schema, RLS, constraints and functions — done 2026-12-02
Migrations in `supabase/migrations/` (households, fiscal-year configuration and records, RLS by
household, frozen configuration, closed-cycle locks, audit log, `create_household`,
`start_fiscal_year`, `copy_fiscal_year`, `pay_statement`, `close_cycle`) with pgTAP tests in
`supabase/tests/database/`, run against a local stack (applied to the live project on 2026-12-04). Left for
later: installment plans with their parcels in one call (G11), closing a fiscal year (G28), card items
that cross the year boundary (G21).

### G8. Session handling — done 2026-12-03
`Session` refreshes the access token a minute before it expires (or halfway through a shorter
lifetime) and saves the project URL with the rotated refresh token in a `TokenStore`
(`FileTokenStore`, mode 0600, natively; `BrowserTokenStore`, `localStorage`, on the web). At
startup it resumes a token saved for the same project URL. A refused refresh signs out and
forgets the token; a network or server failure keeps the session and retries in 30 s. Sign-out
revokes the token on the server (`/auth/v1/logout`) and clears the store. Password reset is not
done; it is not in this gap's scope.

### G9. Async transport — done 2026-12-02
`oeconomicae-storage` has a non-blocking `HttpTransport` (callback-based, no async runtime):
`ureq` on a worker thread natively, the browser's `fetch` on `wasm32`. `SupabaseClient` does
password sign-in, PostgREST (`rest`) and RPC (`rpc`) on top of it. `Session` owns the client;
`auth.signIn` starts a request and `Session::poll` applies the result, so `ui-egui` no longer
spawns threads. Checked natively against the local stack (`examples/local_stack.rs`); the
browser's `fetch` was first run in the web app on 2026-12-04 (G14).

### G22. Domain model over Supabase — done 2026-12-03
`oeconomicae-storage` has a row codec (`rows.rs`): `RowWriter` turns each model type into its
table's row, and `SupabaseClient::list_years` / `load_year` read a whole fiscal year (one
request, child tables embedded) back into a `LoadedYear` checked by the model's constructors.
Amounts travel as decimal text both ways (`NUMERIC` cast to `text` in the select,
`Money::from_decimal_str` / `to_decimal_string`); a JSON number for an amount is refused. After
sign-in the engine loads the year that holds today, else the latest with cycles; years of more
than one household are refused as unsupported. `examples/year_round_trip.rs` writes a synthetic
year through the codec, starts it, records one of each record and reads it back equal on the
local stack. Write commands come with the features that need them (G19, G10, G11), and so does
the choice of how new rows get their ids on every target. Cycle closing state (`closed_at`, bank
balance) is not read yet; the model has no place for it until G10.

## P2: features

### G19. Fiscal-year configuration — done 2026-12-03
The Configurações screen (`crates/ui-egui/src/settings.rs`) creates the household, lists the
fiscal years and opens one, creates a year with its cycles, and, while the year is configuring,
edits its cycles, money accounts (opening balance; a card's closing and due days and paying
account), sections (every attribute of `gemini.md` §2.2) and recurring templates. It shows what
is missing before the year can start (the model's `validate`), starts it, then shows the frozen
configuration read-only and copies it to the next year (first cycle the day after). Forms are
typed in the Brazilian notation (`1.234,56`, `24/12/2026`) and become command params in pure,
tested functions (`forms.rs`, `format.rs`). The engine commands check each change with the model
before one request writes it, and errors name the accounts and sections. Model, time and money
error messages are in Portuguese. Checked in the app against the local stack (resumed sign-in,
remove refused and allowed, start, copy form); typing into fields could not be automated there.

### G10. Cycle view — done 2026-12-03
The Ciclo screen (`crates/ui-egui/src/cycle.rs`) is the main one. For a chosen cycle and
checking account it shows Saldo transferido, the Principal items with "Executado" (ticking
records today kept inside the cycle), transfers, each sub-sheet's total spent and its budget
reserve, closing adjustments and the cycle's balance, in planned and actual inflow and outflow
columns. Each sub-sheet opens with its budget (spent, remaining, an overspending alert), its
spendings, a quick entry and a per-cycle budget change; a card sub-sheet also shows the open
statement's budget (the next cycle's), which purchases made now count against. Items are added,
edited and removed, transfers added and removed, recurring items generated, and the cycle closed
against the bank balance (the difference and its reason shown before sending), only with its card
purchases paid (since 2026-12-29; before, they were left unpayable). A closed cycle is
read-only. The engine commands behind it check every change with the model and against closed
cycles. The table's rows are built by a pure, tested function. Checked in the app against the
local stack (recurring items, Executado ticked and unticked, sub-sheet forms, validation);
closing was not clicked through there because typing into fields could not be automated, and is
covered by the engine tests and the `configure_year` example. Card statements are G11.

### G11. Cards and statements — done 2026-12-03
The Cartão screen (`crates/ui-egui/src/card.rs`) shows, for a card and the cycle a statement is
paid in, the statement (closing and due dates, open or paid) and the purchases and parcels it
pays, or offers to open it with the card's usual dates and the purchases waiting for it. Each
item is checked ("conferido"), its amount corrected, or moved to the next statement; totals show
what is checked; paying settles everything at once; installment purchases are entered there.
Engine: `statement.create` (one per card and cycle, collecting the purchases that count there),
`entry.check`, `entry.moveToNextStatement`, `statement.pay`, `installment.add` (parcel 1 on the
purchase, parcel `k` on the first day of the `k − 1`-th cycle after it). New purchases and
parcels go on the open statement that pays them, or the next one when it is already paid. An
unpaid card purchase is not locked by its purchase date, in the engine and the database.
Purchases and parcels that would be paid after the year went to G21 (done 2026-12-04). Checked in the
app against the local stack: opening a statement with 3 items, checking two, a refused move,
paying R$ 449,76, and the Ciclo screen showing it.

### G12. Dropped 2026-12-02
Accounting views (chart of accounts, ledger, trial balance, DRE): there is no double entry.
Reports by section are G23.

### G13. Household members and audit — done 2026-12-04
The owner's rules (2026-12-04): the owner invites by e-mail in Configurações › Família; whoever
signs in with that e-mail, confirmed, sees the invitation and accepts it (the login screen has
"Criar conta", Auth's own sign-up, since the app holds only the anon key). Members do the day to
day (entries, transfers, budgets, statements, installments, recurring items); the owner alone
sets up fiscal years, closes cycles and manages members. Hovering an entry in Ciclo or Cartão
shows who created it and who changed it last, in local time. The database enforces it
(migration `0007_members`): an `owner_only` trigger on the configuration tables, the cycles and
the household (so it holds inside definer functions too), `household_invites` written only
through `invite_member`, `cancel_invite`, `remove_member`, `my_invites` and `accept_invite`
(which require a confirmed e-mail), and `entries.created_by`/`updated_by` stamped by a trigger;
joining and leaving are audited. The engine gates the owner's commands by role and reads the
household again when a year names an author it does not know yet. Checked with pgTAP
(`members`), engine tests, the `configure_year` example on the local stack (a member signs up,
accepts, records an entry and cannot close a cycle) and in the web app (invite, sign-up, accept,
the member's read-only Configurações, the tooltip).

### G14. Web app, on the phone too — web app done 2026-12-04
The web app is `apps/oeconomicae` built for `wasm32` with Trunk (`src/web.rs`, `index.html`,
`Trunk.toml`): it fetches `supabase.properties` from beside the page (only the URL and anon key
are copied there), keeps the sign-in in `localStorage`, and reads the browser's clock and
`crypto.getRandomValues`. Checked in a browser against the local stack: sign-in, loading a year,
a write, resuming the sign-in after a reload, sign-out, and the missing-settings hint.

The layout for narrow screens was done on 2026-12-29 (`ui-egui/src/layout.rs`, `cycle_list.rs`):
below 600 dp, bottom navigation (Ciclo, Lançar, Cartão, Mais) and the cycle as a list. The
other screens and the forms followed on 2026-12-30: nothing scrolls sideways on a phone.

Still to do: a touch-friendly quick entry. Done: a touch-friendly quick-entry screen for
spending. (Reports went to G23.) The Android app was dropped on 2026-12-30: the web app fits the
phone.

### G15. Text and number format — done 2026-12-04
Amounts are written by `Money::to_br_string` (`-1.234,56`), dates and times by the
`to_br_string` of `oeconomicae-time` (`24/12/2026`, `24/12/2026 10:19`) and cycles by
`Cycle::to_br_string` (`24/Dez a 23/Jan`, as `docs/sheets/gemini.md` §3.1 writes them); the
engine's messages and the UI (`ui-egui/src/format.rs`, which also reads typed text back) use
them. Fixed on the way: the top bar showed today's cycle as `2027-02-24..2027-03-23`, and the
engine's messages wrote amounts without thousand dots. Checked with unit tests, a UI test that
reads the app's accessibility tree, and in the web app. Was: amounts not formatted as
`1.234,56`; done: pt-BR number and date formatting in one place.

### G16. Visual check tool — done 2026-12-04
`cargo run -p oeconomicae-ui-egui --example snapshots -- [dir]` draws the app offscreen
(`egui_kittest` with wgpu; a software adapter is enough) with the demo household on a fixed day
and saves Ciclo and Cartão in the light and the dark theme as PNG (default `target/snapshots`);
since G24, the login screen and every sidebar screen.
`OeconomicaeApp::new` no longer needs eframe's creation context and `OeconomicaeApp::show`
draws a frame, so the harness drives the real app; its tests also read the app's accessibility
tree without a GPU (`tests/it/app.rs`). Relatórios was added with G23. Configurações is not pictured: it needs a signed-in
household. Was: no offscreen snapshot example.

### G23. Reports — done 2026-12-04
`docs/sheets/gemini.md` §3.4: `oeconomicae_analytics::report` totals each section and its items
(entries with the same description, compared without case or edge spaces) as inflows and
outflows, planned and actual, for one cycle or the whole year; an entry counts in the cycle the
cycle view counts it in (card purchases in the cycle their statement is paid). `balance_history`
gives each money account's balance at the end of every cycle (cards hold none). Transfers
between the household's accounts and balance adjustments are not inflows or outflows; they show
in the balances. The Relatórios screen (`ui-egui/src/reports.rs`) picks a cycle or the year and
shows Entradas, Saídas, their difference and the balances of the cycles started so far. Checked
with hand-computed analytics tests, UI tests (lines from the demo household, the screen read
through the accessibility tree), the `snapshots` example and the web app on the local stack.

### G24. Screens left as placeholders — done 2026-12-04
Every sidebar entry now draws a screen of its own. **Lançar** (`quick_entry.rs`, the quick
entry of `docs/ui-design.md`): section (the first sub-sheet by default), direction when the
section takes both, date (today), description and amount; before sending it shows what is left
of the budget the entry counts against (for a card purchase, the open statement's), and after
it the entries dated today. **Contas** (`accounts.rs`): each account's opening balance and
balance today (a card: its statement days and who pays it), and a money account's movements in
a cycle or the year, each with the balance after it, to compare with the bank
(`oeconomicae_analytics::movements`). **Orçamentos** (`budgets.rs`): each section with a budget,
cycle by cycle (budget, spent, left). **Conciliação** left the sidebar: the manual check of a
statement is in Cartão, and the PDF import (G18) will bring its own screen. Also: the login
screen has the theme button; the chosen theme is kept in the user's Auth profile
(`user_metadata.theme`, command `profile.setTheme`), so it follows them to every device with
nothing stored on it, and until one is chosen the app follows the system's theme; Configurações
shows the demo year read-only, and the `snapshots` example pictures the login screen and every
sidebar screen. Checked with analytics, engine and UI tests (screens read through the
accessibility tree), the `snapshots` example, and the web app on the local stack (the theme
saved and restored after a reload, a spending recorded through Lançar and shown in Contas).

### G21. Card items across the year boundary — done 2026-12-04
The owner's rule (`docs/sheets/gemini.md` §5, 2026-12-04): a card purchase lives in the year it
is paid in, recorded there with its own date. Since 2026-12-06 every record is in the cycle it
was recorded in, so such a purchase simply goes in the cycle that pays it (the lead-in window of
the first version is gone). An installment purchase keeps the parcels paid
in its year. A year copied from another starts only when that one is over (every cycle closed,
every card purchase paid); then its copied accounts open with their origin's closing balance (no
typing; the copy records `copied_from` on accounts and sections), and the remaining parcels
continue as a carried purchase (`installment_plans.continues`), one per cycle, the rest waiting
for the year after. The engine loads the previous year with a configuring copy, computes the
parcels and shows the balances; `start_fiscal_year` writes it all in one transaction and checks
that nothing is left behind. Checked with pgTAP (`year_boundary`), engine tests, the
`configure_year` example on the local stack (2028 opened at 2027's closing, a parcel carried)
and in the web app (Configurações shows the carried balances and why 2028 cannot start yet).

### G25. Reopening a fiscal year to adjust it — done 2026-12-05
Asked by the owner on 2026-12-05 (`docs/sheets/gemini.md` §5). The owner reopens an operating
year until its last cycle ends ("Reabrir para ajustes" in Configurações; migration
`0009_reopen_until_end` replaced the first rule, the calendar year of its label); entries wait
until "Retomar operação", which validates the configuration again. Accounts and sections the
records use keep their behaviour (`InUse` in the model; `private.account_in_use` and
`private.section_in_use` in the configuration guard). Cycles: at first they stayed as they were;
since 2026-12-06 (migration `0010_move_reopened_cycles`, applied to the live project the same day) the open
ones change their dates in "Editar ciclos" while a closed one keeps its own, the year keeps its
first day, and new ones go after the last; since 0011 (records keep their cycle) it may also
end earlier. Migration `0008_reopen_year` with `reopen.test.sql`; engine tests in
`crates/engine/tests/it/reopen.rs`. Applied to the live project on 2026-12-05.

### G26. User preferences: theme and font size — done 2026-12-05
Asked by the owner on 2026-12-05. A Preferências screen in the sidebar holds the user's own
settings; the first group, Tela, has the theme (Claro, Escuro; it left the top bar, the login
screen keeps its button) and the font size (Pequena, Normal, Média, Grande, Muito grande). The font size
is egui's zoom factor (0,9, 1, 1,5, 2 and 3; Grande and Muito grande were first 1,15 and 1,3, which read too small;
Média was added on 2026-12-29), so text, fields, buttons and gaps scale together and the
layout keeps its proportions; egui's own zoom keys are off, so the size is always the saved one.
Both are kept per user in the Auth profile (`user_metadata.theme` and `.font_size`, commands
`profile.setTheme` and `profile.setFontSize`) and applied when the app starts with the saved
sign-in. Checked with storage and engine tests, the `snapshots` example, and the web app on the
local stack (dark and the largest size saved in `auth.users` and restored after a reload).

### G27. The app's health — done 2026-12-29
Asked by the owner on 2026-12-29: metrics of the server and of the page in the browser. The Saúde
screen (`ui-egui/src/health.rs`) checks the site, Supabase Auth and the database through the
command `health.check`, every 60 seconds while it is open, and shows each one's answer time,
average, slowest and availability; and the page's opening time, download, memory, drawing time
and published version. It also opens from the login screen. Nothing is stored (rule 8), so it
tells only what this device saw since the app opened; watching the servers while nobody has the
app open would need a service outside it.

### G28. Closing a fiscal year — done 2026-12-29
The `closed` state existed in the model and the database, but nothing led to it. The owner closes
an operating year once every cycle is closed ("Encerrar exercício" in Configurações, after a
confirmation; command `year.close`, function `close_fiscal_year`, migration `0013_close_year`).
It is the last state: the year is only read, does not reopen, and still hands its closing balances
to the next one. Tests in `close_year.test.sql` and the `close_year.rs` of the engine and the UI.
Applied to the live project on 2026-12-29.

### G29. Backup — done 2026-12-30
Asked by the owner on 2026-12-30: Supabase's free plan keeps no backups. "Exportar backup (SQL)" in
Saúde (command `backup.export`, `storage/src/backup.rs`) downloads one SQL script with the
structure and the household's rows, which rebuilds the database on an empty project
(`docs/supabase.md` › Backup). It is made by hand: a scheduled one would need a service outside the
app.

### G30. Printing the cycles — done 2026-12-31
Asked by the owner on 2026-12-31. Imprimir, at the top of Ciclo, opens a dialog with the year's
cycles, all ticked, and exports the ticked ones as one PDF (`ui-egui/src/print.rs`,
`crates/exporters`), as the chosen account sees them.

## Later

- G17. Dropped 2026-12-02: the app starts from zero; the spreadsheet is not imported.
- G18. Card statement PDF import with suggested matches, always approved by the user.

## Revision history

- 2026-12-31: G30 (printing the cycles) added and done.
- 2026-12-30: G29 (backup) added and done.
- 2026-12-30: G14: the Android app dropped; quick entry remains.
- 2026-12-30: G14: every screen and form fits a phone.
- 2026-12-29: G28 (closing a fiscal year) added and done.
- 2026-12-29: G10: a cycle closes only with its card purchases paid.
- 2026-12-29: G14: the layout for narrow screens done; the Android app and quick entry remain.
- 2026-12-29: G27 (the app's health) added and done.
- 2026-12-29: G26: font size Média (1,5×), between Normal and Grande.
- 2026-12-06: records keep the cycle they were recorded in; dates only inform (0011). G21 and
  G25 updated.
- 2026-12-06: migration 0011 applied to the live project.
- 2026-12-06: migration 0010 applied to the live project.
- 2026-12-06: G25: a reopened year's open cycles change their dates (0010).
- 2026-12-05: G26: Grande and Muito grande 2× and 3×; Preferências scrolls, one size per line.
- 2026-12-05: G26 (user preferences: theme and font size) added and done.
- 2026-12-05: G25: a year reopens until its last cycle ends (0009).
- 2026-12-05: G25 (reopening a fiscal year) added and done.
- 2026-12-04: migrations 0001–0007 applied to the live project.
- 2026-12-04: G24 (placeholder screens, theme kept in the profile) added and done.
- 2026-12-04: G23 (reports) added and done.
- 2026-12-04: G15 and G16 done.
- 2026-12-04: G13 done.
- 2026-12-04: G5 done.
- 2026-12-04: G21 done.
- 2026-12-04: G6 done; G14's web app done, Android and the phone screens remain.
- 2026-12-03: G11 done; M5 complete.
- 2026-12-03: G11 engine side done; the screen remains.
- 2026-12-03: G10 done; M4 complete.
- 2026-12-03: G10 engine side done; the screen remains.
- 2026-12-03: G19 done; M3 complete.
- 2026-12-03: G19 engine side done; the screens remain.
- 2026-12-03: G22 done; M2 complete.
- 2026-12-03: G8 done; G22 (domain model over Supabase) added.
- 2026-12-02: G9 done; G8 no longer needs to clear the password.
- 2026-12-02: G7 done; G21 (card items across the year boundary) added.
- 2026-12-02: G4 done; M1 complete.
- 2026-12-02: G20 done.
- 2026-12-02: G2 and G3 done; balances moved from G2 to the new G20.
- 2026-12-02: G1 done.
- 2026-12-02: no double entry: G2 replaces the double-entry model; G12 (accounting views) dropped;
  G19 (fiscal-year configuration) added at the top of P2.
- 2026-12-02: G17 (spreadsheet import) dropped; G11 notes that parcels post on payment.
- 2026-12-02: rebuilt against `docs/sheets/gemini.md`: added domain model, household, cards,
  accounting views; removed local persistence and local mode; renumbered.
- 2026-12-02: rewritten from the code as it is.
- 2026-11-16: first version.
