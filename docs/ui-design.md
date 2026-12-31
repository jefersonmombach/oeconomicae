# UI design

Design tokens, screens and conventions for the `egui` UI (`crates/ui-egui`), which runs in the
browser, on the computer and on the phone, from one code base. The UI is thin: it draws what `Session` returns and
sends changes through `Session`.

## Goals

- **The spreadsheet, kept.** The main screen is the per-cycle view the family already uses:
  Principal block with planned and actual columns, budgets, card totals, carried balance. Its
  blocks come from the sections configured for the fiscal year, not from fixed screens.
- **Quick entry on the phone.** Spending is entered in the field, in a few taps.
- **Numbers line up.** Amounts are right-aligned with tabular figures, formatted `1.234,56`.

## Tokens

All colours and sizes come from `theme::Tokens` (`crates/ui-egui/src/theme.rs`), with `dark()` and
`light()` sets. Never write a colour or radius literal in a panel; add a token.

Tokens today:

| Token | Use |
|---|---|
| `bg_panel`, `bg_card` | window background, cards |
| `input_bg`, `input_border` | text fields |
| `text_primary`, `text_muted` | body text, secondary text |
| `accent` | active widget, links |
| `status_online`, `status_offline` | Supabase connection state |
| `over_budget` | negative amounts and overspent budgets, always with a minus sign or text |
| `sidebar_width`, `radius_md` | layout |
| `narrow_below`, `touch_target` | the width, in dp, below which a window gets the phone's layout; the least height of what is touched there |

Add these as the screens that need them land:

- `inflow`, `outflow`, `transfer`, `executed`, `closed`: states in the cycle view. Always pair
  colour with a sign, icon or text (the spreadsheet colours positive, negative and zero balances).
- `focus`: keyboard focus ring.
- `row_height`, spacing steps.

## Screens

The screens today are login and the `Screen` enum in `crates/ui-egui/src/state.rs`, in sidebar
order: Ciclo (the main screen), Lançar, Cartão, Contas, Orçamentos, Relatórios, Configurações,
Preferências, Saúde. The login screen has the theme button; signed in, the theme and the font size are
chosen in Preferências and kept in the user's profile. Until a theme is chosen the app follows
the system's; the font size scales the whole UI (egui's zoom: text, fields, buttons and gaps
alike), so screens keep their proportions at every size. After sign-in, a user with no household or no
fiscal year lands on Configurações. Forms take amounts as `1.234,56` (also `1234,56` or `12.50`)
and dates as `dd/mm/aaaa`, masked as they are typed (`06122027` shows `06/12/2027`); `format.rs`
turns them into the engine's forms. After Lançar saves, the cursor goes back to its date. In
Ciclo, a new item (in Principal or a subsheet's line) is dated today; after a new Principal item
saves, the next one opens with the cursor in Descrição; opening a subsheet, or launching on its
line, puts the cursor in its date. The target set, from `docs/sheets/gemini.md`:

| Screen | Content | Requirement |
|---|---|---|
| Login | e-mail/password sign-in; clear error when offline | gemini.md §1 |
| **Ciclo** (main) | cycle picker; Saldo Transferido; Principal with Executado, Entrada/Saída Prevista and Realizada; subsheet totals; budget reserves; transfers; totals and cycle balance; close cycle against the bank balance; Imprimir: a dialog with the year's cycles, all ticked, exports the ticked ones as one PDF, after a cover with the family and its members, with or without the sub-sheets' spendings | §2.4, §3.2, `docs/target-app-parity.md` |
| Seção | one subsheet section (e.g. Débito, Crédito, Combustível, Parceladas): budget if it has one, entries, total, balance (may be negative) | §2.2, §3.2 |
| Cartão | statements; purchases and parcels per statement; check against the statement (corrects planned amounts); move to next statement; pay (settles everything on it); order (column titles) and search by date, description and amount, which never change the statement's totals; new purchase on the chosen statement, or in installments from it on | §3.2.3, §3.3 |
| Lançar | quick entry: amount, description, section, date (defaults to today). A card purchase goes to the open statement's budget and shows what is left, e.g. "Crédito — fatura de 28-Fev: restam R$ 312,40" | original.txt (entry in the field), gemini.md §3.2.2 |
| Contas | each account's opening balance and balance today (a card: statement days, who pays it); a money account's movements in a cycle or the year, each with the balance after it, to compare with the bank | §2.1, §2.4 |
| Orçamentos | each section with a budget, cycle by cycle: budget, spent, left (changed in Ciclo); at the top, a cycle, a checkbox per section and Comunicar Situação, which copies the checked sections' situation as text (card sections in the next cycle, the open statement's) | §3.2.2, §5 |
| Relatórios | inflows and outflows by section and item, per cycle and fiscal year; balance history per money account | §3.4 |
| Configurações | fiscal year setup before operation (money accounts and opening balances, sections and their attributes, cycles, recurring templates), start the year, copy to next year; household members. Year setup is read-only while the year operates; the owner can reopen it for adjustments until its last cycle ends ("Reabrir para ajustes"), which pauses entries until "Retomar operação", and closes it for good once every cycle is closed ("Encerrar exercício", confirmed first) | §2.2, §2.3, §3.1 |
| Preferências | the user's own settings, kept in their profile: Tela (theme Claro/Escuro; font size Pequena, Normal, Média, Grande, Muito grande) | asked by the owner on 2026-12-05 |
| Saúde | whether the site, Auth and the database answer, how fast and how often (checked every 60 s while the screen is open, kept in memory); the page in this browser: opening time, download, memory, drawing time, published version. Also opens from the login screen, for when signing in fails. Signed in, it ends with the backup of the database | asked by the owner on 2026-12-29 |

## Layout

- **Wide (browser, tablet):** sidebar with the screens; the cycle view as a table with all six
  columns.
- **Narrow (phone, below about 600 dp):** bottom navigation (Ciclo, Lançar, Cartão, Mais); the
  cycle view as a list of blocks, each row showing description, executed state and the relevant
  amount, with details on tap. "Lançar" is one tap from anywhere.

`layout.rs` decides which one a window gets and draws the bottom navigation; `cycle_list.rs` draws
the list. The width is measured without the font size's zoom, so a large font does not turn a wide
window into a phone's. Mais lists the other screens and the account (who is signed in, Sair). On a
phone the status bar shows only when there is an error. An outflow is a negative amount in the
list, which has one amount column. The other screens are lists too, built from the same rows
(`cycle_list.rs`: `text_row`, `tap_row`, `block_frame`) or, where a table is mostly text, with each
cell on its own line (`layout::grid`): in Cartão a tap on an item opens its actions; Contas shows
each movement's balance below it; Relatórios shows the actual amount with the planned one below, and
the balances in a block per cycle; Orçamentos shows what is left with the budget and the spent below.
Nothing scrolls sideways up to the font size Grande: a form's labels go above its fields when they do
not fit beside them (`layout::is_tight`).

## Waiting for Supabase

From the moment a change is sent until the year read after it is loaded, a spinner over a dimmed
backdrop (`waiting.rs`) locks the whole app: no click, key or screen-reader action gets through.
It also covers the sign-in, the loading of a year and the preferences. It follows
`Session::waiting`, so a new action is covered without code of its own; do not add a loading
state to a button. Requests the session makes on its own (a token refresh, the member list, a health check) do
not lock. A request fails after 30 seconds without an answer, which unlocks the app and shows
the error. A field that takes the focus after a save waits for the unlock (`waiting::locked`).

## Pasting

The browser does not know the fields egui draws, so it never offers its own menu on them. A long
touch (or a right click) on any text field opens the app's, with Colar (`paste.rs`). It follows
what was pressed, so a new field is covered without code of its own. The browser may ask the user
before giving the clipboard's text; when it refuses, or there is no text, the screen says so.

## Language and number format

- UI text is Brazilian Portuguese, written directly in the code for now.
- Amounts `1.234,56` (with `R$` where a column header does not say it); dates `dd/mm/aaaa`;
  cycles as `24/Dez a 27/Jan` (`Ciclo 1 · 24/Dez a 27/Jan` in pickers). The text comes from
  `Money::to_br_string` and the `to_br_string` of `oeconomicae-time`; `ui-egui/src/format.rs`
  uses them and reads typed text back. Do not format amounts or dates anywhere else.

## Accessibility

- Every action works by keyboard on the web with no trap; keyboard navigation moves `egui` focus
  (`request_focus`), not only a highlight.
- Text contrast at least 4.5:1, controls 3:1, in both themes.
- Colour is never the only signal (negative amounts also have a minus sign; executed items also
  have a check).
- Controls have a name that matches their visible label, so screen readers (AccessKit) read them.

## Visual checks

Check both themes and both layouts with synthetic data. `cargo run -p oeconomicae-ui-egui
--example snapshots` saves the login screen and every sidebar screen with the demo household in both themes and both layouts, and
Preferências at the largest font size, as PNG
(`target/snapshots`); for a signed-in Configurações, run the app and screenshot it. Pictures go in the PR
description.

## Revision history

- 2026-12-31: Imprimir: a checkbox leaves the sub-sheets out; a cover, and the time of printing.
- 2026-12-31: Ciclo: Imprimir exports the chosen cycles as a PDF.
- 2026-12-30: no Android version: the phone uses the web app.
- 2026-12-30: every screen and form fits a phone, up to the font size Grande.
- 2026-12-30: Cartão, Contas and Relatórios are lists on a phone.
- 2026-12-29: the narrow layout: bottom navigation and the cycle as a list below 600 dp.
- 2026-12-30: the backup in Saúde.
- 2026-12-29: the Saúde screen, also reached from the login screen.
- 2026-12-29: Preferências: font size Média, between Normal and Grande.
- 2026-12-29: Cartão: Nova compra, beside Nova compra parcelada, enters a purchase on the chosen
  statement.
- 2026-12-29: Cartão: the items are ordered by clicking Data, Descrição or Valor, and searched by
  the same three in one field.
- 2026-12-30: a long touch on a text field opens a menu with Colar.
- 2026-12-29: every action that goes to Supabase locks the app, with a spinner, until its answer
  is loaded; requests on the web give up after 30 seconds, as the native ones did.
- 2026-12-29: Cartão: Excluir on each unpaid item, with a confirmation dialog.
- 2026-12-10: Orçamentos: Comunicar Situação copies the text instead of opening an e-mail;
  checkboxes choose the sections, and a card section is told in the next cycle.
- 2026-12-07: Orçamentos: one Comunicar Situação at the top, with a cycle picker (it was
  beside each cycle row).
- 2026-12-07: Orçamentos: Comunicar Situação beside each cycle, a `mailto:` link to the other
  members with each section's budget, spent and left in that cycle.
- 2026-12-07: Ciclo dates new items today and places the cursor: Descrição for the next
  Principal item, the date in a subsheet's line when it opens and after each launch.
- 2026-12-07: Lançar lists the entries of its section and cycle, whatever their dates, the
  latest first (it listed the ones dated today).
- 2026-12-06: date fields masked to `dd/mm/aaaa` as they are typed; Lançar puts the cursor
  back in the date after a save.
- 2026-12-05: Preferências: theme and font size (the whole UI scales), kept in the user's
  profile; the theme left the top bar.
- 2026-12-04: Lançar, Contas and Orçamentos; Conciliação left the sidebar; the theme on the login
  screen, kept in the user's profile (G24).
- 2026-12-04: the Relatórios screen.
- 2026-12-04: pt-BR format in one place (G15); the `snapshots` example (G16).
- 2026-12-03: the Cartão screen; changing a screen's cycle or account redraws it next frame.
- 2026-12-03: the Ciclo screen replaces Visão Geral; `over_budget` token.
- 2026-12-03: the Configurações screen exists; pt-BR input for amounts and dates.
- 2026-12-02: no double entry: Contábil screen replaced by Relatórios; Configurações holds the
  fiscal-year setup; sections instead of envelopes.
- 2026-12-02: quick entry uses the open statement's Crédito envelope.
- 2026-12-02: aligned with `docs/sheets/gemini.md`: cycle view as the main screen, card and quick
  entry screens, phone layout; desktop considerations removed.
- 2026-12-02: rewritten to list the tokens and screens that exist.
