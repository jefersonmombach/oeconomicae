# Supabase

How Oeconomicae uses Supabase: what works today, the target design, and the rules that keep the
household's data safe. Supabase is the **only** store: the app is online only and talks to it
through its API (Auth, PostgREST, RPC). The data model is in `docs/architecture.md` › Domain
model; the requirements are `docs/sheets/gemini.md` §2.

## Today

- **Configuration:** `supabase.properties` (gitignored) with `supabase.url` and
  `supabase.anon_key`, parsed by `SupabaseConfig` in `crates/storage`. See
  `docs/development.md` › Supabase configuration.
- **Client:** `SupabaseClient` in `crates/storage`, over a non-blocking `HttpTransport` (`ureq`
  on a worker thread natively, `fetch` in the browser): `sign_in_with_password` (posts to
  `/auth/v1/token?grant_type=password`), `refresh_session` (`grant_type=refresh_token`),
  `sign_out` (`/auth/v1/logout?scope=local`), `rest` (PostgREST, as the signed-in user; writes ask for
  the affected rows) and `rpc` (`/rest/v1/rpc/<function>`). PostgREST errors come back as
  `StorageError::Api` with the HTTP status, the PostgreSQL code and the message (plus hint).
  Table and function names are checked before any request.
- **Session:** `Session` holds the tokens and user info, refreshes the access token a minute
  before it expires, and saves the project URL with the refresh token in a `TokenStore` (a 0600
  file natively, `localStorage` on the web). At startup it resumes a token saved for the same
  URL; a refused refresh signs out and clears it. Auth rotates refresh tokens, so each refresh
  saves the new one. Sign-out revokes the token on the server. This token is the only thing the
  app keeps on the device. The user's display preferences are kept in their Auth
  profile instead (`user_metadata.theme`, `dark` or `light`; `user_metadata.font_size`, `small`,
  `normal`, `medium`, `large` or `extra_large`; each written alone with `PUT /auth/v1/user`, which merges
  it into the profile), and come back with each sign-in and refresh.
- **Database:** the schema, policies, triggers and functions below exist as migrations in
  `supabase/migrations/`, tested with pgTAP against a local stack (`supabase/tests/database/`).
  Migrations 0001–0007 were applied to the live project on 2026-12-04, 0008–0009 on 2026-12-05
  0010–0011 on 2026-12-06, 0012 on 2026-12-10 and 0013 on 2026-12-29, with the owner's approval; its schema matches the local stack's. After sign-in the app reads the fiscal year that
  holds today (`load_year`: one request, child tables embedded, `NUMERIC` columns cast to
  `text`); writing goes through the row codec (`RowWriter`, amounts sent as decimal strings),
  and the configuration commands (G19) write through it; record commands come with G10.
- No storage buckets.

## Security rules

1. The app only ever holds the **anon (publishable) key**. The `service_role` key never goes in the
   app, the repository, `supabase.properties` or a log.
2. **Every table has Row Level Security enabled.** Rows belong to a household; policies allow
   access only to members of that household. A table without RLS is a bug.
3. Operations that touch several rows (transfers, statement payment, cycle closing, starting a
   fiscal year) go through database functions, so they happen completely or not at all.
4. Storage buckets (statement PDFs, later) are **private**; object paths start with the household
   id and policies check membership.
5. Passwords are never stored. On the web, the session lives in browser storage.
6. Changes to the live project (schema, policies, functions, buckets, keys) are made through
   migrations in the repository and need the owner's approval.

## Schema

Migrations: `20261202000001_households.sql` (households, members, audit log, helpers),
`20261202000002_fiscal_years.sql` (configuration and records, invariants, RLS),
`20261202000003_functions.sql` (RPC).

Every table of a fiscal year has `id uuid primary key`, `household_id`, `fiscal_year_id`,
`created_at` and `updated_at`. Foreign keys include `fiscal_year_id`, and
`(fiscal_year_id, household_id)` references `fiscal_years`, so a row can only point at rows of its
own year and household. Who changed what is in `audit_log`; entries also carry `created_by` and
`updated_by`, shown in the app. Amounts are
`NUMERIC(14,2)`, never floating point; the currency is BRL. Helpers live in the `private` schema,
which the Data API does not expose.

| Table | Holds |
|---|---|
| `households`, `household_members` | the family and its users (`user_id`, role `owner` or `member`, `email`) |
| `household_invites` | pending invitations: household, e-mail (lower case), who invited; written only by the functions below |
| `fiscal_years` | label, state (`configuring`, `operating`, `reopened`, `closed`), `copied_from` year |
| `cycles` | start and end dates; `closed_at`, `bank_account_id` and `bank_balance`, set by `close_cycle` |
| `money_accounts` | name, kind (`checking`, `card`), `closing_day`, `due_day` and `paid_from_account_id` (cards only), opening balance |
| `sections` | name, `position`, `display`, `direction`, `means_account_id`, `settlement`, default `budget` (null = no budget), `installments_allowed` |
| `recurring_templates` | section, description, flow, estimated amount |
| `budgets` | cycle, section, amount (overrides the section's default) |
| `statements` | cycle (one per card and cycle), card account, closing and due dates; `paid_amount` and `paid_at`, set by `pay_statement` |
| `installment_plans` | section, purchase date, description, total, `installment_count` (2 to 120) |
| `entries` | cycle (a card purchase on a statement: the statement's), section, date (informative), description, flow, planned amount, `settled_amount` and `settled_at` (null while planned), statement, installment plan, number and count, `checked` (checked against the card statement), `created_by` and `updated_by` (stamped by a trigger) |
| `transfers` | cycle, date (informative), from account, to account, amount |
| `adjustments` | cycle, account, date, amount, reason |
| `audit_log` | household, table, row id, action, user, time, old and new row (written by a trigger) |

### Invariants enforced in the database

- **Membership.** Every table has RLS: a member of a household reads and writes its rows, nobody
  else does; `anon` has no privileges. Households are created by `create_household`; members join
  by invitation (below).
- **Cycles** never overlap, within a year or across the household's years (exclusion constraint).
  Contiguity is checked when the year starts.
- **Frozen configuration.** `cycles`, `money_accounts`, `sections` and `recurring_templates`
  change only while their year is `configuring` (trigger), or within limits while it is
  `reopened`: an account the records use (`private.account_in_use`) keeps everything but its
  name and, while the year's first cycle is open, its opening balance unless it was copied
  from the previous year (0012), a section they use (`private.section_in_use`) everything but its name, position and
  display, and neither is deleted; cycles are not deleted, a closed one keeps its dates, the
  first keeps its start, and new ones go after the last (0010); the year may end earlier (0011).
  A year is deleted only while configuring.
- **Records** (`entries`, `transfers`, `adjustments`, `budgets`, `statements`,
  `installment_plans`) change only while their year is `operating`, and never in a closed cycle,
  old or new (trigger). Entries, transfers, adjustments and statements name their cycle
  (`cycle_id`, a cycle of their year); their dates only inform and may be any day (0011, decided
  on 2026-12-06). A purchase on a statement is in the statement's cycle, and a statement stays in
  its cycle.
- **States move only through functions.** Users cannot write `fiscal_years.state` or a cycle's
  closing columns (column grants).
- **Entries** respect their section: direction allows the flow; a statement only with a card
  section and that card; installments only where the section allows them (trigger). A transfer
  has two different accounts and a positive amount; an installment number is between 1 and the
  count (check constraints).
- **Owner and members.** Only the owner changes `fiscal_years`, `cycles`, `money_accounts`,
  `sections`, `recurring_templates`, `adjustments` and the household itself (trigger
  `private.owner_only`, named `*_access` so it fires before the `*_guard` triggers; being a
  trigger, it also holds inside definer functions such as `start_fiscal_year` and
  `close_cycle`). Members write the records. Without a signed-in user (migrations) it does not
  apply.
- **Authorship.** `entries.created_by` and `updated_by` are set from `auth.uid()` by a trigger,
  whatever the client sends; the operation guard ignores `updated_by` when telling a settlement
  from an edit.
- **Audit.** Every change to a fiscal-year table, to `household_members` and to
  `household_invites` writes `audit_log`, with the user; users can read their household's log and
  cannot write it.

The rest of the configuration rules (a checking account exists, a card is paid from a checking
account, a card settlement exactly when the means is a card, installments only on cards, templates
fit their section) are checked by `start_fiscal_year`, the same as `Configuration::validate`.

Balances are not stored. The app computes them (`oeconomicae-analytics`); `close_cycle` computes
the same balance in SQL (`private.account_balance`) to compare it with the bank's.

### Functions (RPC)

Single-row writes (entries, transfers, budgets, statements, settling a Principal item) go straight
through the Data API, checked by RLS and the triggers. Functions are for operations that move a
state or touch several rows; each runs in one transaction.

- `create_household(name) → uuid`: the household, with the caller as owner.
- `invite_member(email) → uuid`, `cancel_invite(id)`, `remove_member(user)`: the owner's; an
  e-mail already a member or invited is refused, and the owner cannot be removed.
- `my_invites() → (id, household_name, invited_by, created_at)`: the invitations for the
  caller's e-mail, only once it is confirmed in Auth.
- `accept_invite(id) → uuid`: joins that household as a member, for a confirmed e-mail and a
  caller in no household yet; the invitation is used up.
- `start_fiscal_year(year, plans, parcels)`: validates the configuration and cycles (contiguous;
  the day after the `copied_from` year) and moves the year to `operating`. For a copied year, the
  previous one must be over (every cycle closed, every card purchase paid); each account copied
  from it opens with its origin's closing balance (`private.account_balance`), an account closing
  with money must have been copied, and the carried installment purchases (`plans`, rows with
  `continues`) and their parcels (`parcels`, computed by the engine) are written, with a check
  that every purchase with parcels left continues here. Security definer, checks membership.
- `reopen_fiscal_year(year)`: moves an operating year to `reopened`, only until its last cycle
  ends (today in Brazil's official time, `America/Sao_Paulo`; 0009 replaced 0008's calendar-year
  rule). Records wait until it
  resumes. Owner only (the `fiscal_years_access` trigger); security definer, checks membership.
- `resume_fiscal_year(year)`: checks the reopened year's configuration again
  (`private.check_year_configuration`, the same checks as `start_fiscal_year` makes of the year
  itself), that no record is dated after its last cycle and that a later year starts the day
  after it ends (0010), and moves it back to `operating`. Nothing is carried from the previous
  year again.
- `close_fiscal_year(year)`: moves an operating year with every cycle closed to `closed`, its last
  state (0013): the guards refuse any change to it and it does not reopen. The next year starts
  from it as from an operating one. Owner only (the `fiscal_years_access` trigger); security
  definer, checks membership.
- `create_fiscal_year(household, year, label, cycles)`: a new year in `configuring` with its
  cycles (`[{id, start_date, end_date}]`, at least one), in one transaction. Ids come from the
  client.
- `set_fiscal_year_cycles(year, cycles)`: replaces the cycles of a configuring year. For a
  reopened year (0010) every existing cycle must be in `cycles` by id; an open one may take other
  dates, a closed one keeps its own; the year starts on the same day and does not end earlier;
  the others, after the last, are inserted. The overlap constraint waits for the end of the
  update (`deferrable`), and the cycles must leave no gap.
- `copy_fiscal_year(from, year, label, cycles)`: the next year in `configuring`, with its cycles
  and a copy of the money accounts, sections and templates (new ids, same references; each copied
  account and section records its origin in `copied_from`, checked to be in the year copied
  from).
- `create_statement(id, year, cycle, card, closing, due, entries)`: a card's statement in a cycle and the purchases of that cycle
  it collects (chosen by the engine), in one transaction.
- `create_installment_plan(plan, parcels)`: an installment purchase and its parcels paid in the
  year (one `installment_plans` row and at least one `entries` row, as JSON), in one
  transaction.
- `pay_statement(statement, date) → numeric`: settles every unsettled item of the statement at its
  planned (checked) amount on `date` and records the paid amount.
- `close_cycle(cycle, account, bank_balance, reason) → numeric`: compares the computed balance of
  a checking account through the cycle (`private.account_balance`: the cycle's settled records
  and the earlier cycles') with the bank's; a difference needs a reason and is
  recorded as an adjustment; earlier cycles must be closed first; then the cycle is locked.
  Security definer, checks membership. Returns the difference. That the cycle's card purchases
  are paid is checked by the engine (`cycle.close`), not here.

A card purchase made before the year (paid in it) goes in the cycle of the statement that pays
it, with its own date. Users cannot write `continues`.

## Migrations

SQL migrations live in `supabase/migrations/` and pgTAP tests in `supabase/tests/database/`. A
migration that adds a table also enables RLS and adds its policies in the same file. Run them
against the local stack (`docs/development.md` › Database):

```sh
supabase start
supabase db reset     # applies every migration to the local database
supabase test db      # runs the pgTAP tests
```

`supabase db push` applies new ones to the live project, only with the owner's approval. The live
project's migration history uses the file versions (`20261202000001` …), so a push sends only the
migrations it does not have yet.

On 2026-12-04 the live project's advisors reported, after 0001–0007: security definer functions
callable by signed-in users (intended: each checks membership or ownership itself), leaked
password protection off in Auth (an Auth setting, the owner's choice), and, for performance,
composite foreign keys without a covering index and indexes not used yet (an empty database).

## Backup

`SupabaseClient::back_up` (`crates/storage/src/backup.rs`) writes the household's database as one SQL
script, with the anon key and the user's own access: no database function and no `service_role` key.

- **Structure:** the files of `supabase/migrations/`, compiled into the app, and their versions in
  `supabase_migrations.schema_migrations`. It is what the repository says, not read from the live
  project. A unit test fails when a migration or a table is missing from the lists in `backup.rs`.
- **Users:** the members and whoever `invited_by`, `created_by` or `updated_by` names, without
  passwords, which the API never shows.
- **Rows:** each table in pages ordered by key, until an empty page (the API caps a page at
  `max_rows`), copied from the JSON text to literals. The tables' own triggers are off while they
  go in; foreign keys and checks still hold.
- **One moment:** the audit log is read last, and the backup is refused when it grew meanwhile.

Checked on 2026-12-30 by restoring a backup made through PostgREST into an empty PostgreSQL 16 with a
stand-in for Supabase's `auth` schema: `pg_dump` of the structure and every row came out the same.

## Revision history

- 2026-12-30: the backup.
- 2026-12-30: no Android version; its session storage rule removed.
- 2026-12-29: 0013: `close_fiscal_year`; applied to the live project the same day.
- 2026-12-10: 0012 applied to the live project (through the SQL Editor).
- 2026-12-10: 0012: a reopened year's account in use corrects its typed opening balance while
  the first cycle is open.

- 2026-12-06: 0011: records keep the cycle they were recorded in (`cycle_id` on entries,
  transfers, adjustments and statements, filled from the old date rule); locks and balances by
  cycle; a reopened year may end earlier.
- 2026-12-06: 0011 applied to the live project (through the SQL Editor; its version recorded
  in the migration history by hand).
- 2026-12-06: 0010 applied to the live project.
- 2026-12-06: 0010: a reopened year's open cycles change their dates.
- 2026-12-05: the font size in the Auth profile (`user_metadata.font_size`); no migration.
- 2026-12-05: 0009: a year reopens until its last cycle ends; applied to the live project.
- 2026-12-05: 0008: reopening an operating year to adjust it (`reopened` state,
  `reopen_fiscal_year`, `resume_fiscal_year`, the configuration guard's limits), applied to the
  live project the same day.
- 2026-12-04: migrations 0001–0007 applied to the live project.
- 2026-12-04: G13: `household_invites` and the member functions, owner-only configuration,
  `entries.created_by`/`updated_by`, membership audit.
- 2026-12-04: G21: lineage (`copied_from`) on money accounts and sections, carried installment
  purchases (`continues`), card purchases from the lead-in, and `start_fiscal_year` carrying the
  previous year's closing balances and parcels.

- 2026-12-03: G11: `entries.checked`, `create_statement`, `create_installment_plan`; an unpaid card
  purchase is not locked by its purchase date.
- 2026-12-03: G19: `create_fiscal_year`, `set_fiscal_year_cycles`; `copy_fiscal_year` takes the
  new year's id and cycles, so a year the app creates always has cycles.
- 2026-12-03: G22: fiscal years read and written through the row codec.
- 2026-12-03: G8: token refresh, saved sign-in, server-side sign-out.
- 2026-12-02: G9: non-blocking client for Auth, PostgREST and RPC on every target.
- 2026-12-02: G7: schema, RLS, invariants and functions as migrations, tested with pgTAP;
  per-row `created_by`/`updated_by` replaced by the audit log; `execute_entry` and
  `record_transfer` dropped (single-row writes); `create_household` added.
- 2026-12-02: `money_accounts.paid_from` for cards.
- 2026-12-02: no double entry: schema rebuilt around fiscal-year configuration (money accounts,
  sections, templates), entries, transfers, adjustments and an audit log; functions for starting
  and copying a year, transfers, statement payment and cycle closing.
- 2026-12-02: card items post on statement payment (`pay_statement`).
- 2026-12-02: aligned with `docs/sheets/gemini.md`: online only (sync section removed), household
  RLS, posting functions, schema for cycles, planning and cards.
- 2026-12-02: first version.
