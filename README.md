# Oeconomicae

A family finance spreadsheet, rebuilt as an app in Rust that keeps the spreadsheet's per-cycle
view, with sections configured each year.

> **Status: pre-alpha.** The web app covers the spreadsheet's yearly routine: it sets up a fiscal
> year, records entries, transfers, budgets and card purchases in Supabase, pays card statements
> and closes cycles against the bank balance. Still missing: the Android app and the layout for
> narrow screens. See [ROADMAP.md](ROADMAP.md) and the
> [spreadsheet parity](docs/target-app-parity.md).

- **The spreadsheet, made safe:** each pay cycle shows planned and actual amounts, budgets and
  card statements; balances are computed, transfers are atomic and closed cycles are locked.
- **Configurable:** sections (budgeted or not, debit or card) are set up before the year starts
  and can be adjusted every year.
- **One Rust code base:** `egui`/`eframe` in the browser (WebAssembly) and on Android (planned).
  No Electron, no web view.
- **Exact money:** integer centavos; no floating point.
- **Supabase:** login and data for the whole household, online only.

## Get started

```sh
git clone https://github.com/jefersonmombach/oeconomicae.git
cd oeconomicae
cp supabase.properties.example supabase.properties   # fill in your project's URL and anon key
cargo run -p oeconomicae      # desktop build, for development
cd apps/oeconomicae && trunk serve   # the web app (needs Trunk)
```

Linux needs a few system packages first; see [docs/development.md](docs/development.md).

## Documentation

| Read | For |
|---|---|
| [MANUAL.md](MANUAL.md) | how to use the app, in Portuguese: setup, entries, card, results |
| [docs/sheets/gemini.md](docs/sheets/gemini.md), [original.txt](docs/sheets/original.txt) | what the app must do (source of truth) |
| [ROADMAP.md](ROADMAP.md) | stage, milestones, current focus |
| [docs/architecture.md](docs/architecture.md) | what is built today and the target design |
| [docs/development.md](docs/development.md) | build, run, configure, test |
| [docs/contributing.md](docs/contributing.md) | rules, adding a command, PR checklist |
| [docs/gaps.md](docs/gaps.md) | ranked work list |
| [docs/target-app-parity.md](docs/target-app-parity.md) | how the spreadsheet works, and how far along we are |
| [docs/supabase.md](docs/supabase.md) | auth, schema, security rules, database functions |
| [docs/ui-design.md](docs/ui-design.md) | tokens, screens, accessibility |
| [AGENTS.md](AGENTS.md) | rules for coding agents |
| [SECURITY.md](SECURITY.md) | reporting a vulnerability |

The specification was inspired by [storytold](https://github.com/storytold).

## Licence

[MIT](LICENSE). Third-party assets are listed in [ATTRIBUTION.md](ATTRIBUTION.md).
