-- Households, their members and the audit log; the helpers every policy and trigger uses.
-- Rules: docs/supabase.md › Security rules.

create extension if not exists btree_gist with schema extensions;

-- Helpers live in `private`, which the Data API does not expose.
create schema if not exists private;
revoke all on schema private from public;
grant usage on schema private to authenticated;

create table public.households (
  id uuid primary key default gen_random_uuid(),
  name text not null check (char_length(btrim(name)) between 1 and 200),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

create table public.household_members (
  household_id uuid not null references public.households (id) on delete cascade,
  user_id uuid not null references auth.users (id) on delete cascade,
  role text not null default 'member' check (role in ('owner', 'member')),
  created_at timestamptz not null default now(),
  primary key (household_id, user_id)
);
create index household_members_user_id_idx on public.household_members (user_id);

-- Who changed what. Written only by the `private.audit` trigger. No foreign key to
-- `households`, so the log outlives what it describes.
create table public.audit_log (
  id bigint generated always as identity primary key,
  household_id uuid not null,
  table_name text not null,
  row_id uuid not null,
  action text not null check (action in ('insert', 'update', 'delete')),
  user_id uuid,
  at timestamptz not null default now(),
  old_row jsonb,
  new_row jsonb
);
create index audit_log_household_id_at_idx on public.audit_log (household_id, at desc);

-- The households of the signed-in user. Security definer so the policy on
-- `household_members` does not recurse into itself.
create function private.user_household_ids()
returns setof uuid
language sql
stable
security definer
set search_path = ''
as $$
  select household_id from public.household_members where user_id = (select auth.uid())
$$;
revoke all on function private.user_household_ids() from public, anon;
grant execute on function private.user_household_ids() to authenticated;

create function private.touch_updated_at()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  new.updated_at := now();
  return new;
end;
$$;

-- Appends one row to `audit_log` per change. Security definer: users cannot write the log.
create function private.audit()
returns trigger
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_old jsonb := case when tg_op <> 'INSERT' then to_jsonb(old) end;
  v_new jsonb := case when tg_op <> 'DELETE' then to_jsonb(new) end;
  v_row jsonb := coalesce(v_new, v_old);
begin
  insert into public.audit_log (household_id, table_name, row_id, action, user_id, old_row, new_row)
  values (
    (v_row ->> 'household_id')::uuid,
    tg_table_name,
    (v_row ->> 'id')::uuid,
    lower(tg_op),
    (select auth.uid()),
    v_old,
    v_new
  );
  return null;
end;
$$;
revoke all on function private.audit() from public, anon, authenticated;

create trigger households_touch before update on public.households
  for each row execute function private.touch_updated_at();

alter table public.households enable row level security;
alter table public.household_members enable row level security;
alter table public.audit_log enable row level security;

create policy households_member on public.households
  for all to authenticated
  using (id in (select private.user_household_ids()))
  with check (id in (select private.user_household_ids()));

create policy household_members_member on public.household_members
  for select to authenticated
  using (household_id in (select private.user_household_ids()));

create policy audit_log_member on public.audit_log
  for select to authenticated
  using (household_id in (select private.user_household_ids()));

-- Nothing for anon. Households are created by `create_household`; members are managed later
-- (gaps G13); the log is read-only.
revoke all on public.households, public.household_members, public.audit_log from anon, authenticated;
grant select on public.households, public.household_members, public.audit_log to authenticated;
grant update (name) on public.households to authenticated;

-- Creates a household with the signed-in user as its owner.
create function public.create_household(p_name text)
returns uuid
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_user uuid := (select auth.uid());
  v_id uuid;
begin
  if v_user is null then
    raise exception 'sign in to create a household' using errcode = '42501';
  end if;
  insert into public.households (name) values (p_name) returning id into v_id;
  insert into public.household_members (household_id, user_id, role) values (v_id, v_user, 'owner');
  return v_id;
end;
$$;
revoke all on function public.create_household(text) from public, anon;
grant execute on function public.create_household(text) to authenticated;
