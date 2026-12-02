# Supabase

How Oeconomicae uses Supabase: what works today, the target design, and the rules that keep user
data safe.

## Today

- **Configuration:** `supabase.properties` (gitignored) with `supabase.url` and
  `supabase.anon_key`, parsed by `SupabaseConfig` in `crates/storage`. See
  `docs/development.md` › Supabase configuration.
- **Sign-in:** `SupabaseAuthClient::sign_in_with_password` posts to
  `/auth/v1/token?grant_type=password` over `ureq` with the platform certificate verifier. Native
  only; on `wasm32` it returns an "unsupported" error (gaps G11).
- **Session:** access and refresh tokens, user id, e-mail and display name, held in memory by
  `Session`. No refresh, no persistence (gaps G10).
- Nothing else: no tables, policies, buckets or sync.

## Security rules

1. The app only ever holds the **anon (publishable) key**. The `service_role` key never goes in the
   app, the repository, `supabase.properties` or a log.
2. **Every table has Row Level Security enabled**, with policies that limit rows to their owner
   (`user_id = auth.uid()`). A table without RLS is a bug.
3. Storage buckets are **private**; object paths start with the owner's user id and policies check
   it.
4. Tokens are stored with the OS keyring on desktop. Passwords are never stored.
5. Changes to the live project (schema, policies, buckets, keys) are made through migrations in the
   repository and need the owner's approval.

## Target design

### Schema (draft)

Mirror the document model, one row per entity, all with `user_id uuid not null references
auth.users`, `id uuid primary key`, `updated_at timestamptz`:

| Table | Holds |
|---|---|
| `ledgers` | a book of accounts (a user may have several) |
| `accounts` | accounts and categories, with currency code and scale |
| `transactions` | date, description, ledger |
| `splits` | transaction, account, `amount_minor numeric` (not float), memo |
| `budgets` | planned amount per category per month |

Amounts are stored as integers in minor units with the currency's scale on the account, never as
floating point. Whether the zero-sum rule is also enforced in the database (a constraint trigger
per transaction) is part of the sync decision below.

### Migrations

SQL migrations live in `supabase/migrations/` and are applied with the Supabase CLI (`supabase db
push` against the project, `supabase start` for a local stack). Each migration that adds a table
also enables RLS and adds its policies in the same file.

### Sync

Open decision 1 in `docs/architecture.md` decides between local-first and server-first. Either way
the design must answer, before code is written:

- What is the unit of sync? A whole transaction with its splits, so a partial sync can never leave
  an unbalanced transaction.
- How are conflicts resolved when two devices edit the same transaction offline? Last-write-wins
  per transaction is the simplest option that keeps the zero-sum rule.
- How are deletions propagated (tombstones)?
- How does the app show sync state (online, offline queue, error)?

### Storage

Receipts and backups go in a private bucket, at `<user_id>/<ledger_id>/<content hash>`.

## Revision history

- 2026-12-02: first version, from the code and the sync section of the old architecture doc.
