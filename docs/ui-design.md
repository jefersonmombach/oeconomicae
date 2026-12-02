# UI design

Design tokens, screens and conventions for the `egui` shell (`crates/ui-egui`). The UI is thin:
it draws what `Session` returns and sends changes through `Session`.

## Goals

- **Spreadsheet-familiar, ledger-strict.** People coming from a spreadsheet expect dense tables,
  keyboard entry (`Tab`, `Enter`, arrows), inline totals and month columns. The ledger still
  refuses unbalanced entries.
- **Same app everywhere.** One `egui` code base for Linux, Windows and the browser.
- **Numbers line up.** Amounts are right-aligned with tabular figures and the currency's own
  number of decimals.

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
| `sidebar_width`, `radius_md` | layout |

Add these as the screens that need them land:

- `income`, `expense`, `transfer`, `reconciled`, `warning`, `danger`: financial states. Always pair
  colour with a sign, icon or text.
- `focus`: keyboard focus ring.
- `row_height`, spacing steps: register density.

## Shell and screens

```text
+--------------------------------------------------------------+
| Oeconomicae   Período: 2026-11   [theme]   [user · Sair]      |
+--------------+-----------------------------------------------+
| Visão Geral  | Active screen                                 |
| Contas       |                                               |
| Lançamentos  |                                               |
| Orçamentos   |                                               |
| Relatórios   |                                               |
| Conciliação  |                                               |
| Configurações|                                               |
+--------------+-----------------------------------------------+
```

The screens are the `Screen` enum in `crates/ui-egui/src/state.rs`. Today only the login screen,
the overview text and the accounts list draw anything; the others say they are under construction.

| Screen | Target content | Spreadsheet source |
|---|---|---|
| Login | Supabase e-mail/password sign-in; local mode | — |
| Visão Geral | balances, month income vs. expense, upcoming bills | see `docs/target-app-parity.md` |
| Contas | account list with balances | |
| Lançamentos | virtualized register with inline entry and split editor | |
| Orçamentos | categories × months matrix: planned, actual, difference | |
| Relatórios | cash flow and category charts | |
| Conciliação | statement lines vs. ledger (later) | |
| Configurações | theme, currency, Supabase account | |

Fill in the "Spreadsheet source" column from `docs/target-app-parity.md` as each screen is
designed, so every screen traces to something the spreadsheet does.

## Language and number format

- UI text is Brazilian Portuguese today, hardcoded in `state.rs` and `lib.rs`. If the app is to be
  translatable, move strings behind keys before there are many of them (open decision 3 in
  `docs/architecture.md`).
- Number and date display follow the user's locale (`1.234,56`, `dd/mm/aaaa` for pt-BR), separate
  from the currency: the currency decides the decimals, the locale decides the separators.

## Accessibility

- Every action works by keyboard with no trap; keyboard navigation moves `egui` focus
  (`request_focus`), not only a highlight.
- Text contrast at least 4.5:1, controls 3:1, in both themes.
- Colour is never the only signal (negative amounts also have a minus sign).
- Controls have a name that matches their visible label, so screen readers (AccessKit) read them.

## Platforms

- Desktop: HiDPI through `pixels_per_point`, native file dialogs through `rfd` (L6 only).
- Web: the sidebar becomes a drawer below about 800 px; file open/save uses browser upload and
  download.

## Visual checks

Check both themes with synthetic data. There is no offscreen snapshot tool yet (gaps G15); run the
app and screenshot it. Screenshots go in the PR description.

## Revision history

- 2026-12-02: rewritten to list the tokens and screens that exist; added language, number format
  and accessibility sections.
