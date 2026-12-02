# Supabase

How Oeconomicae uses Supabase: what works today, the target design, and the rules that keep the
household's data safe. Supabase is the **only** store: the app is online only and talks to it
through its API (Auth, PostgREST, RPC).

## Today

- **Configuration:** `supabase.properties` (gitignored) with `supabase.url` and
  `supabase.anon_key`, parsed by `SupabaseConfig` in `crates/storage`. See
  `docs/development.md` › Supabase configuration.
- **Sign-in:** `SupabaseAuthClient::sign_in_with_password` posts to
  `/auth/v1/token?grant_type=password` over `ureq`. Native only; on `wasm32` it returns an
  "unsupported" error (gaps G9).
- **Session:** tokens and user info held in memory by `Session`. No refresh (gaps G8).
- Nothing else: no tables, policies, functions or buckets.

## Security rules

1. The app only ever holds the **anon (publishable) key**. The `service_role` key never goes in the
   app, the repository, `supabase.properties` or a log.
2. **Every table has Row Level Security enabled.** Rows belong to a household; policies allow
   access only to members of that household. A table without RLS is a bug.
3. Writes to the ledger go through the posting function, not direct inserts, so an entry and its
   lines are written together or not at all.
4. Storage buckets (statement PDFs, later) are **private**; object paths start with the household
   id and policies check membership.
5. Passwords are never stored. On the web, the session lives in browser storage; on Android, in
   the platform's secure storage.
6. Changes to the live project (schema, policies, functions, buckets, keys) are made through
   migrations in the repository and need the owner's approval.

## Schema (draft)

All tables have `id uuid primary key`, `household_id uuid not null`, `created_by` and
`updated_by uuid references auth.users`, `created_at` and `updated_at timestamptz`. Amounts are
`NUMERIC(14,2)`, never floating point.

| Table | Holds |
|---|---|
| `households`, `household_members` | the family and its users (`user_id`, role) |
| `fiscal_years` | year label |
| `cycles` | fiscal year, start date, end date; an exclusion constraint forbids overlaps |
| `charts_of_accounts` | name, fiscal year, `active` (one active per fiscal year) |
| `accounts` | chart, code, name, kind (asset, liability, equity, income, expense) |
| `journal_entries` | date, description, cycle (derived from the date) |
| `journal_lines` | entry, account, debit, credit |
| `recurring_templates` | description, estimated amount, direction, accounts |
| `planned_items` | cycle, template (optional), description, planned in/out, executed, entry (once executed) |
| `envelopes` | cycle, kind (débito, crédito, combustível), budget |
| `envelope_items` | envelope, date, description, amount, statement (Crédito only), entry (Débito and Combustível at once; Crédito when the statement is paid) |
| `cards` | liability account, closing day, due day |
| `statements` | card, closing date, due date, paid entry |
| `statement_items` | statement, envelope item, installment parcel or subscription, checked |
| `installment_plans` | card, purchase date, description, total, count |

### Invariants enforced in the database

- A journal entry's lines balance: a deferred constraint trigger checks
  `sum(debit) = sum(credit)` per entry at commit.
- Cycles of a fiscal year do not overlap (exclusion constraint on the date range); contiguity is
  checked by the Rust core when cycles are created.
- One active chart of accounts per fiscal year (partial unique index).

### Functions (RPC)

- `post_entry(entry jsonb)`: inserts an entry and its lines in one transaction and returns its id.
- `execute_planned_item(item uuid, amount numeric, date date)`: posts the entry and marks the item
  executed, atomically.
- `pay_statement(statement uuid, date date)`: posts every item of the statement and the payment from
  checking in one transaction, and marks the statement paid.

Each function checks household membership itself (`security invoker`, so RLS applies).

## Migrations

SQL migrations live in `supabase/migrations/` and are applied with the Supabase CLI: `supabase
start` for a local stack, `supabase db push` for the project. A migration that adds a table also
enables RLS and adds its policies in the same file. RLS and functions are tested against the local
stack.

## Revision history

- 2026-12-02: card items post on statement payment (`pay_statement`).
- 2026-12-02: aligned with `docs/sheets/gemini.md`: online only (sync section removed), household
  RLS, posting functions, schema for cycles, planning and cards.
- 2026-12-02: first version.
