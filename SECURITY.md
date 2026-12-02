# Security

Oeconomicae handles personal financial data and Supabase credentials, so security reports are
welcome.

## Reporting a vulnerability

Report it privately through GitHub: **Security › Report a vulnerability** on this repository.
Do not open a public issue, pull request or discussion for it.

Include what you found, how to reproduce it and what an attacker could do with it. You will get an
answer as soon as possible; this is a one-person project, so there is no fixed response time.

## Scope

In scope: the code in this repository, including how it talks to Supabase (authentication, token
handling, row-level security design, file handling and parsing of imported files).

Out of scope: Supabase itself and other third-party services; report those to their owners.

## Rules the project follows

- Only the Supabase anon key is used by the app; the `service_role` key is never shipped or
  committed.
- Every database table has row-level security limiting rows to their owner.
- No real financial data or secrets are committed. If you find any in the history, report it as a
  vulnerability.

See [docs/supabase.md](docs/supabase.md) › Security rules.
