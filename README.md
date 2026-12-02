# Oeconomicae

A personal finance spreadsheet, rebuilt as a native double-entry finance app in Rust.

> **Status: pre-alpha.** The app starts, signs in to Supabase and shows a navigation shell. It does
> not store transactions yet. See [ROADMAP.md](ROADMAP.md).

- **Native and portable:** `egui`/`eframe` on `wgpu`, for Linux and Windows (64- and 32-bit), and
  the same code in the browser through WebAssembly (planned). No Electron, no web view.
- **Exact money:** amounts are fixed-point integers with their currency; no floating point.
- **Double entry:** every transaction balances to zero.
- **Supabase:** sign-in today; sync between devices and attachments planned.

## Get started

```sh
git clone https://github.com/jefersonmombach/oeconomicae.git
cd oeconomicae
cp supabase.properties.example supabase.properties   # fill in your project's URL and anon key
cargo run -p oeconomicae
```

Linux needs a few system packages first; see [docs/development.md](docs/development.md).

## Documentation

| Read | For |
|---|---|
| [ROADMAP.md](ROADMAP.md) | stage, milestones, current focus |
| [docs/architecture.md](docs/architecture.md) | what is built today and the target design |
| [docs/development.md](docs/development.md) | build, run, configure, test |
| [docs/contributing.md](docs/contributing.md) | rules, adding a command, PR checklist |
| [docs/gaps.md](docs/gaps.md) | ranked work list |
| [docs/target-app-parity.md](docs/target-app-parity.md) | what the spreadsheet does, and how far along we are |
| [docs/supabase.md](docs/supabase.md) | auth, schema, security rules, sync |
| [docs/ui-design.md](docs/ui-design.md) | tokens, screens, accessibility |
| [AGENTS.md](AGENTS.md) | rules for coding agents |
| [SECURITY.md](SECURITY.md) | reporting a vulnerability |

## Licence

[Apache-2.0](LICENSE). Third-party assets are listed in [ATTRIBUTION.md](ATTRIBUTION.md).
