# Development guide

Build, run, configure and test Oeconomicae. Rules are in `AGENTS.md` and `docs/contributing.md`.

## Prerequisites

- Rust stable (pinned by `rust-toolchain.toml`; the workspace needs 1.85+, edition 2024).
- Linux: windowing and GPU headers for `winit`/`wgpu`:
  ```sh
  sudo apt install pkg-config libxkbcommon-dev libwayland-dev libx11-dev libegl1-mesa-dev
  ```
- [Trunk](https://trunkrs.dev), to build and serve the web app (`rust-toolchain.toml` already
  brings the `wasm32-unknown-unknown` target, clippy and rustfmt):
  ```sh
  cargo install --locked trunk
  ```
  Android build instructions arrive with the Android app (gaps G14).
- For the database: Docker and the [Supabase CLI](https://supabase.com/docs/guides/local-development/cli/getting-started).

## Build and run

```sh
cargo run -p oeconomicae                                   # desktop build, for development
cargo run -p oeconomicae -- --config supabase.properties   # with a Supabase project
cargo run -p oeconomicae -- --demo                         # synthetic demo household, no sign-in
```

The app targets the browser and Android; the desktop build is the quickest way to run it while
developing. The Android app does not exist yet (gaps G14).

The desktop build looks for its Supabase configuration in this order:

1. `--config <file>` or `--config=<file>`;
2. the `OECONOMICAE_CONFIG` environment variable;
3. `./supabase.properties`, if it exists.

Without one, the login screen shows a hint to pass `--config` and sign-in does nothing. The app is
online only: there is no mode without Supabase.

After a sign-in the desktop build remembers it in `$XDG_STATE_HOME/oeconomicae/session.json`
(else `~/.local/state/oeconomicae/session.json`, or `%LOCALAPPDATA%\oeconomicae\session.json`
on Windows): the project URL and a refresh token, readable only by you. "Sair" deletes it and
revokes the token; deleting the file also forgets the sign-in.

### Web app

The same crate builds for the browser with Trunk, from `apps/oeconomicae`:

```sh
cd apps/oeconomicae
trunk serve            # http://127.0.0.1:8765, rebuilt on every change
trunk build --release  # the site in target/web, ready to publish
```

The web app reads its Supabase settings from `supabase.properties` beside the page. Trunk copies
there the `supabase.url` and `supabase.anon_key` lines (nothing else) of the file named by
`OECONOMICAE_CONFIG` (a relative path starts at the repository root), else of the repository's
`supabase.properties`. To try the web app against the local stack, put its URL and anon key
(`supabase status`) in a gitignored file such as `local.properties` at the repository root:

```sh
OECONOMICAE_CONFIG=local.properties trunk serve
```

To publish against another project, replace `supabase.properties` in `target/web`. Without it, the login screen says to publish the file and sign-in stays off. The
sign-in is remembered in the browser's `localStorage` until "Sair". The Supabase API accepts
requests from any origin, so the page may be served from any host.

### Publishing the web app

`.github/workflows/deploy-web.yml` publishes the site to GitHub Pages in the public repository
`jefersonmombach/oeconomicae-web` (this one is private, and Pages on a free account needs a
public repository). It runs after CI passes on a push to `main`, or by hand (`gh workflow run
deploy-web.yml`). It builds with `trunk build --release --public-url /oeconomicae-web/` and
replaces the Pages repository's `main` with a single commit holding the site.

Everything published can be read by anyone, `supabase.properties` included. That is expected: the
URL and the anon key reach every browser that opens the app, and the data is protected by sign-in
and RLS. The `service_role` key never goes there.

One-time setup:

```sh
# A deploy key that can write only to the Pages repository.
ssh-keygen -t ed25519 -N "" -C oeconomicae-web-deploy -f deploy_key
gh repo deploy-key add deploy_key.pub --repo jefersonmombach/oeconomicae-web --allow-write \
  --title "deploy from oeconomicae"
gh secret set WEB_DEPLOY_KEY --repo jefersonmombach/oeconomicae < deploy_key
rm deploy_key deploy_key.pub

# The project the site signs in to (the values in supabase.properties).
gh variable set SUPABASE_URL --repo jefersonmombach/oeconomicae --body "https://<ref>.supabase.co"
gh variable set SUPABASE_ANON_KEY --repo jefersonmombach/oeconomicae --body "<anon key>"
```

After the first deploy has created the branch, turn Pages on, serving `main` from the root:

```sh
gh api -X POST repos/jefersonmombach/oeconomicae-web/pages \
  -f 'source[branch]=main' -f 'source[path]=/'
```

The site is then at `https://jefersonmombach.github.io/oeconomicae-web/`. Put that address in
the Supabase project's Authentication › URL Configuration › Site URL, so the confirmation link of
"Criar conta" leads back to it.

### Supabase configuration

```sh
cp supabase.properties.example supabase.properties
```

Fill in `supabase.url` and `supabase.anon_key` from your project's API settings. The file is
gitignored. Only the anon (publishable) key belongs here, never the `service_role` key. More in
`docs/supabase.md`.

## Build profiles

`[profile.dev]` uses `opt-level = 1` for workspace crates and `2` for dependencies, so debug builds
stay usable. Use `--release` for timing.

## `cargo xtask`

```sh
cargo xtask layers    # check crate layering against xtask/src/layers.rs
cargo xtask wasm      # cargo check --workspace --target wasm32-unknown-unknown (excluding xtask)
cargo xtask ci        # fmt --check, clippy -D warnings, tests, layers
cargo xtask version   # print the workspace version
```

## CI

`.github/workflows/ci.yml` runs on every push to `main` and every pull request, in two jobs:
`cargo xtask ci` then `cargo xtask wasm`; and the database, which starts only Supabase's Postgres
(the migrations applied), runs `supabase test db` and `supabase db lint --fail-on error`. It uses
no secret and never reaches the live project.

## Tests

```sh
cargo test --workspace                   # everything
cargo test -p oeconomicae-money          # one crate
cargo test -p oeconomicae-money --lib    # skip doctests while iterating
```

Unit tests live next to the code in `#[cfg(test)] mod tests`. Integration tests, when a crate needs
them, go in one binary per crate: `crates/<name>/tests/it/main.rs`.

## Database

The schema, policies and functions are migrations in `supabase/migrations/`; their pgTAP tests are
in `supabase/tests/database/`. Run them against a local stack (Docker); nothing reaches the live
project:

```sh
supabase start -x realtime,storage-api,imgproxy,mailpit,studio,edge-runtime,logflare,vector,supavisor
supabase db reset     # re-applies every migration
supabase test db      # pgTAP
supabase stop
```

`-x` skips the services the app does not use. To check the app's HTTP client against it (sign-up
of a synthetic user, sign-in, RPC, PostgREST, a database error, token refresh and sign-out; it
refuses non-local URLs):

```sh
eval "$(supabase status -o env | grep -E '^(API_URL|PUBLISHABLE_KEY)=')"
API_URL=$API_URL PUBLISHABLE_KEY=$PUBLISHABLE_KEY cargo run -p oeconomicae-storage --example local_stack
```

`year_round_trip` writes a synthetic fiscal year through the row codec, starts it, records one of
each record and checks that it reads back the same (same variables):

```sh
API_URL=$API_URL PUBLISHABLE_KEY=$PUBLISHABLE_KEY cargo run -p oeconomicae-storage --example year_round_trip
```

`configure_year` drives the engine's commands as the screens do: a new user creates the
household and fiscal year 2027, adds accounts, sections and a template, changes the cycles,
starts the year, records the first cycle (recurring items, Executado, a spending, a transfer, a
budget, a card purchase and an installment purchase, the statement that collects them, checked
and corrected), closes it against a bank balance 12,50 below the computed one (one adjustment),
moves a purchase to the next statement, pays the first statement, and copies the year to 2028;
then it pays the second statement, closes 2027's last cycles, and starts 2028, checking it opens
at 2027's closing balances with the parcel still to pay, and takes a purchase from 2027's last
cycle:

```sh
API_URL=$API_URL PUBLISHABLE_KEY=$PUBLISHABLE_KEY cargo run -p oeconomicae-engine --example configure_year
```
 Tests use synthetic users and data and roll back.
`supabase db push` to the live project needs the owner's approval (`AGENTS.md` rule 2).

## Visual checks

```sh
cargo run -p oeconomicae-ui-egui --example snapshots            # PNGs in target/snapshots
cargo run -p oeconomicae-ui-egui --example snapshots -- <dir>
```

Draws the login screen and every sidebar screen with the demo household on a fixed day, in both
themes, and Preferências at the largest font size (Configurações shows the demo year read-only). It renders with
wgpu, so it needs a GPU adapter; Mesa's software one (llvmpipe) works.

## Cross-platform checks

```sh
cargo xtask wasm
```

## Debugging

- `RUST_LOG` is not wired yet; there is no logging crate in the workspace.
- To try sign-in without your real project, point `--config` at the local stack: `supabase
  status` prints its URL and anon key. Never test against the household's real data.

## Revision history

- 2026-12-04: the `snapshots` example pictures every screen (G24).
- 2026-12-04: the `snapshots` example (gaps G16).
- 2026-12-04: CI; `rust-toolchain.toml` brings clippy, rustfmt and the wasm target.
- 2026-12-04: `configure_year` starts 2028 from 2027 (gaps G21).
- 2026-12-04: `trunk serve` on port 8765; `OECONOMICAE_CONFIG` for the web build.
- 2026-12-04: the web app (Trunk); `cargo xtask wasm` passes.
- 2026-12-03: `configure_year` example.
- 2026-12-03: `year_round_trip` example; the desktop build remembers the sign-in.
- 2026-12-02: `local_stack` example for the HTTP client.
- 2026-12-02: Database section: local stack, migrations and pgTAP tests.
- 2026-12-02: `--demo` flag.
- 2026-12-02: targets are web and Android (desktop for development); online only; Windows
  cross-checks removed.
- 2026-12-02: rewritten to describe only commands and flags that exist. Removed the planned CLI,
  control channel, MCP, corpus, web build and debug variables; they return here when they land.
