# Supabase

How Oeconomicae uses Supabase: what works today, the target design, and the rules that keep the
household's data safe. Supabase is the **only** store: the app is online only and talks to it
through its API (Auth, PostgREST, RPC). The data model is in `docs/architecture.md` › Domain
model; the requirements are `docs/sheets/gemini.md` §2.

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
3. Operations that touch several rows (transfers, statement payment, cycle closing, starting a
   fiscal year) go through database functions, so they happen completely or not at all.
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
| `fiscal_years` | label, state (`configuring`, `operating`, `closed`), copied-from year |
| `cycles` | fiscal year, start date, end date, state (`open`, `closed`), bank balance entered at closing |
| `money_accounts` | fiscal year, name, kind (`checking`, `card`), closing and due days and `paid_from` checking account (cards), opening balance |
| `sections` | fiscal year, name, order, `display`, `direction`, `means` (money account), `settlement`, default budget (null = no budget), `installments_allowed` |
| `recurring_templates` | fiscal year, section, description, estimated amount, direction |
| `budgets` | cycle, section, amount |
| `entries` | cycle, section, date, description, direction, planned amount, settled amount, executed, settled_at, statement, installment plan and number |
| `transfers` | date, from account, to account, amount |
| `installment_plans` | section, purchase date, description, total, count |
| `statements` | card account, closing date, due date, paid amount, paid_at |
| `adjustments` | cycle, money account, amount, reason |
| `audit_log` | table, row id, user, time, previous values (written by triggers) |

### Invariants enforced in the database

- Cycles of a fiscal year do not overlap (exclusion constraint on the date range); contiguity is
  checked by the Rust core when cycles are created.
- Configuration tables (`money_accounts`, `sections`, `recurring_templates`, `cycles`) accept
  inserts and updates only while their fiscal year is `configuring` (trigger).
- `entries`, `transfers`, `budgets` and `adjustments` reject changes in a closed cycle (trigger).
- `transfers.from_account <> to_account`, `amount > 0` (check constraints).
- A section with `settlement = 'on_statement_payment'` has a card as its means; other settlements
  have a checking account (trigger).
- An installment number is between 1 and the plan's count (check constraint).
- Every change to an operational table writes `audit_log` (trigger).

Balances are not stored; a view computes them as opening balance + settled entries + transfers +
adjustments.

### Functions (RPC)

Each function is `security invoker`, so RLS applies, and runs in one transaction.

- `start_fiscal_year(year uuid)`: checks the configuration is complete and moves the year to
  `operating`.
- `copy_fiscal_year(from uuid, label text)`: creates the next year in `configuring` with a copy of
  the configuration.
- `execute_entry(entry uuid, amount numeric, date date)`: settles a Principal item.
- `record_transfer(from uuid, to uuid, amount numeric, date date)`.
- `pay_statement(statement uuid, date date)`: settles every item of the statement and takes the
  paid amount from checking.
- `close_cycle(cycle uuid, bank_balance numeric, adjustment_reason text)`: compares the computed
  checking balance with the bank balance, records an adjustment if a reason is given, refuses
  otherwise, and locks the cycle.

## Migrations

SQL migrations live in `supabase/migrations/` and are applied with the Supabase CLI: `supabase
start` for a local stack, `supabase db push` for the project. A migration that adds a table also
enables RLS and adds its policies in the same file. RLS, constraints and functions are tested
against the local stack.

## Revision history

- 2026-12-02: `money_accounts.paid_from` for cards.
- 2026-12-02: no double entry: schema rebuilt around fiscal-year configuration (money accounts,
  sections, templates), entries, transfers, adjustments and an audit log; functions for starting
  and copying a year, transfers, statement payment and cycle closing.
- 2026-12-02: card items post on statement payment (`pay_statement`).
- 2026-12-02: aligned with `docs/sheets/gemini.md`: online only (sync section removed), household
  RLS, posting functions, schema for cycles, planning and cards.
- 2026-12-02: first version.
