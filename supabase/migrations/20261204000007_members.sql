-- Household members (docs/gaps.md G13; decided by the owner on 2026-12-04):
--
-- * The owner invites a member by e-mail. Whoever signs in with that e-mail, verified, sees the
--   invitation and accepts it. Accounts come from Auth's own sign-up (the app holds only the
--   anon key), so an invitation is only ever accepted by whoever proves the e-mail.
-- * Members do the day to day (entries, transfers, budgets, statements, installments). Setting
--   up fiscal years, closing cycles and managing members are the owner's.
-- * Each entry records who created it and who changed it last; `audit_log` keeps every change.

-- The member's e-mail, shown to the household (auth.users is not exposed).
alter table public.household_members add column email text;
update public.household_members m set email = u.email from auth.users u where u.id = m.user_id;

-- The households where the signed-in user is the owner.
create function private.user_owned_household_ids()
returns setof uuid
language sql
stable
security definer
set search_path = ''
as $$
  select household_id from public.household_members
  where user_id = (select auth.uid()) and role = 'owner'
$$;
revoke all on function private.user_owned_household_ids() from public, anon;
grant execute on function private.user_owned_household_ids() to authenticated;

-- Configuration, closing a cycle and renaming the household are the owner's. A trigger rather
-- than a policy, so it also holds inside security definer functions (`start_fiscal_year`,
-- `close_cycle`). Without a signed-in user (migrations, maintenance) it does not apply. Named
-- `*_access` so it fires before the `*_guard` triggers (same timing fires in name order) and a
-- member hears that the change is the owner's, not that the year is frozen.
create function private.owner_only()
returns trigger
language plpgsql
set search_path = ''
as $$
declare
  v_row jsonb := case when tg_op = 'DELETE' then to_jsonb(old) else to_jsonb(new) end;
  v_household uuid := coalesce(v_row ->> 'household_id', v_row ->> 'id')::uuid;
begin
  if (select auth.uid()) is not null
    and v_household not in (select private.user_owned_household_ids()) then
    raise exception 'only the household owner changes %', tg_table_name using errcode = '42501';
  end if;
  if tg_op = 'DELETE' then
    return old;
  end if;
  return new;
end;
$$;
do $$
declare
  v_table text;
begin
  foreach v_table in array array[
    'fiscal_years', 'cycles', 'money_accounts', 'sections', 'recurring_templates', 'adjustments'
  ] loop
    execute format(
      'create trigger %1$s_access before insert or update or delete on public.%1$I
         for each row execute function private.owner_only()', v_table);
  end loop;
end;
$$;
create trigger households_access before update on public.households
  for each row execute function private.owner_only();

-- Who created an entry and who changed it last, set by the database (never by the client).
alter table public.entries
  add column created_by uuid references auth.users (id) on delete set null,
  add column updated_by uuid references auth.users (id) on delete set null;
create function private.stamp_author()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  if tg_op = 'INSERT' then
    new.created_by := (select auth.uid());
  else
    new.created_by := old.created_by;
  end if;
  new.updated_by := (select auth.uid());
  return new;
end;
$$;
create trigger entries_author before insert or update on public.entries
  for each row execute function private.stamp_author();

-- The operation guard, as before, except that who changed an entry (stamped above, before the
-- guard runs) does not count as a change when telling a settlement from an edit.
create or replace function private.guard_operation()
returns trigger
language plpgsql
set search_path = ''
as $$
declare
  v_old jsonb := case when tg_op <> 'INSERT' then to_jsonb(old) end;
  v_new jsonb := case when tg_op <> 'DELETE' then to_jsonb(new) end;
  v_row jsonb := coalesce(v_new, v_old);
  v_household uuid := (v_row ->> 'household_id')::uuid;
  v_year uuid := (v_row ->> 'fiscal_year_id')::uuid;
  v_state public.year_state;
  v_settling boolean := false;
  v_card boolean := false;
  v_open_card boolean := false;
  v_continued boolean := coalesce(v_row ->> 'continues', '') <> '';
  v_column text;
  v_date date;
  v_placement text := tg_argv[0];
  v_cycle uuid;
begin
  if tg_op = 'UPDATE'
    and (v_new ->> 'fiscal_year_id' <> v_old ->> 'fiscal_year_id'
      or v_new ->> 'household_id' <> v_old ->> 'household_id') then
    raise exception 'a row cannot move to another fiscal year or household';
  end if;

  select state into v_state from public.fiscal_years where id = v_year;
  if not found then
    -- The year is being deleted and this row goes with it.
    if tg_op = 'DELETE' then
      return old;
    end if;
    return new;
  end if;
  if v_state <> 'operating' then
    raise exception 'fiscal year % is %, records change only while it is operating', v_year, v_state;
  end if;

  if tg_op = 'UPDATE' and v_old ? 'settled_at' then
    v_settling := v_old ->> 'settled_at' is null
      and v_new ->> 'settled_at' is not null
      and (v_old - '{settled_amount,settled_at,updated_at,updated_by}'::text[])
        = (v_new - '{settled_amount,settled_at,updated_at,updated_by}'::text[]);
  end if;

  -- A card purchase not yet paid is not locked by its purchase date: it counts in the cycle its
  -- statement is paid in, and checking that statement may correct it or move it to the next.
  if v_row ? 'statement_id' then
    select s.settlement = 'on_statement_payment' into v_card
    from public.sections s where s.id = (v_row ->> 'section_id')::uuid;
    v_card := coalesce(v_card, false);
    v_open_card := v_card
      and (v_old is null or v_old ->> 'settled_at' is null)
      and (v_new is null or v_new ->> 'settled_at' is null);
  end if;

  if v_settling then
    if private.is_locked(v_household, (v_new ->> 'settled_at')::date) then
      raise exception 'settlement date % is in a closed cycle', v_new ->> 'settled_at';
    end if;
  else
    if v_new is not null and v_placement is not null and not v_continued
      and not exists (
        select 1 from public.cycles
        where fiscal_year_id = v_year and (v_new ->> v_placement)::date between start_date and end_date
      )
      and not (v_card and private.in_lead_in(v_year, (v_new ->> v_placement)::date)) then
      raise exception 'date % is outside fiscal year %', v_new ->> v_placement, v_year;
    end if;
    foreach v_column in array
      case when v_open_card or v_continued then '{}'::text[] else coalesce(tg_argv, '{}'::text[]) end
    loop
      foreach v_date in array array[(v_old ->> v_column)::date, (v_new ->> v_column)::date] loop
        if v_date is not null and private.is_locked(v_household, v_date) then
          raise exception 'date % is in a closed cycle', v_date;
        end if;
      end loop;
    end loop;
    if v_row ? 'cycle_id' then
      foreach v_cycle in array array[(v_old ->> 'cycle_id')::uuid, (v_new ->> 'cycle_id')::uuid] loop
        if exists (select 1 from public.cycles where id = v_cycle and closed_at is not null) then
          raise exception 'cycle % is closed', v_cycle;
        end if;
      end loop;
    end if;
  end if;

  if tg_op = 'DELETE' then
    return old;
  end if;
  return new;
end;
$$;

-- Pending invitations, one per household and e-mail. Written only by the functions below.
create table public.household_invites (
  id uuid primary key default gen_random_uuid(),
  household_id uuid not null references public.households (id) on delete cascade,
  email text not null check (
    email = lower(btrim(email)) and char_length(email) between 3 and 254 and email like '%_@_%'
  ),
  invited_by uuid references auth.users (id) on delete set null,
  created_at timestamptz not null default now(),
  unique (household_id, email)
);
create index household_invites_email_idx on public.household_invites (email);
alter table public.household_invites enable row level security;
create policy household_invites_member on public.household_invites
  for select to authenticated
  using (household_id in (select private.user_household_ids()));
revoke all on public.household_invites from anon, authenticated;
grant select on public.household_invites to authenticated;

-- Membership changes are audited like any record; a member row has no `id`, so its user's id
-- is the row id.
create or replace function private.audit()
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
    coalesce(v_row ->> 'id', v_row ->> 'user_id')::uuid,
    lower(tg_op),
    (select auth.uid()),
    v_old,
    v_new
  );
  return null;
end;
$$;
create trigger household_members_audit after insert or update or delete on public.household_members
  for each row execute function private.audit();
create trigger household_invites_audit after insert or update or delete on public.household_invites
  for each row execute function private.audit();

-- The signed-in user's e-mail, only when verified.
create function private.verified_email()
returns text
language sql
stable
security definer
set search_path = ''
as $$
  select lower(email) from auth.users
  where id = (select auth.uid()) and email_confirmed_at is not null
$$;
revoke all on function private.verified_email() from public, anon, authenticated;

-- The one household the signed-in user owns.
create function private.owned_household()
returns uuid
language plpgsql
stable
security definer
set search_path = ''
as $$
declare
  v_household uuid;
begin
  select household_id into v_household from public.household_members
  where user_id = (select auth.uid()) and role = 'owner';
  if not found then
    raise exception 'only the household owner manages its members' using errcode = '42501';
  end if;
  return v_household;
end;
$$;
revoke all on function private.owned_household() from public, anon, authenticated;

-- Creates a household with the signed-in user as its owner (now with the owner's e-mail).
create or replace function public.create_household(p_name text)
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
  insert into public.household_members (household_id, user_id, role, email)
  values (v_id, v_user, 'owner', (select lower(email) from auth.users where id = v_user));
  return v_id;
end;
$$;

-- Invites `p_email` into the owner's household.
create function public.invite_member(p_email text)
returns uuid
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_household uuid := private.owned_household();
  v_email text := lower(btrim(p_email));
  v_id uuid;
begin
  if exists (select 1 from public.household_members where household_id = v_household and email = v_email) then
    raise exception '% is already a member', v_email using errcode = '23505';
  end if;
  insert into public.household_invites (household_id, email, invited_by)
  values (v_household, v_email, (select auth.uid()))
  on conflict (household_id, email) do nothing
  returning id into v_id;
  if v_id is null then
    raise exception '% is already invited', v_email using errcode = '23505';
  end if;
  return v_id;
end;
$$;

-- Withdraws an invitation of the owner's household.
create function public.cancel_invite(p_id uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_household uuid := private.owned_household();
begin
  delete from public.household_invites where id = p_id and household_id = v_household;
  if not found then
    raise exception 'invitation % not found', p_id using errcode = 'P0002';
  end if;
end;
$$;

-- Removes a member (not the owner) from the owner's household.
create function public.remove_member(p_user uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_household uuid := private.owned_household();
begin
  delete from public.household_members
  where household_id = v_household and user_id = p_user and role = 'member';
  if not found then
    raise exception 'member % not found', p_user using errcode = 'P0002';
  end if;
end;
$$;

-- The invitations waiting for the signed-in user's verified e-mail.
create function public.my_invites()
returns table (id uuid, household_name text, invited_by text, created_at timestamptz)
language sql
stable
security definer
set search_path = ''
as $$
  select i.id, h.name, m.email, i.created_at
  from public.household_invites i
  join public.households h on h.id = i.household_id
  left join public.household_members m on m.household_id = i.household_id and m.user_id = i.invited_by
  where i.email = private.verified_email()
  order by i.created_at
$$;

-- Joins the household of invitation `p_id`, addressed to the signed-in user's verified e-mail.
-- One household per user.
create function public.accept_invite(p_id uuid)
returns uuid
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_user uuid := (select auth.uid());
  v_email text := private.verified_email();
  v_invite public.household_invites;
begin
  if v_email is null then
    raise exception 'confirm your e-mail before accepting an invitation' using errcode = '42501';
  end if;
  select * into v_invite from public.household_invites where id = p_id and email = v_email for update;
  if not found then
    raise exception 'invitation % not found', p_id using errcode = 'P0002';
  end if;
  if exists (select 1 from public.household_members where user_id = v_user) then
    raise exception 'you already belong to a household' using errcode = '23505';
  end if;
  insert into public.household_members (household_id, user_id, role, email)
  values (v_invite.household_id, v_user, 'member', v_email);
  delete from public.household_invites where id = p_id;
  return v_invite.household_id;
end;
$$;

do $$
declare
  v_function text;
begin
  foreach v_function in array array[
    'public.invite_member(text)', 'public.cancel_invite(uuid)', 'public.remove_member(uuid)',
    'public.my_invites()', 'public.accept_invite(uuid)'
  ] loop
    execute format('revoke all on function %s from public, anon', v_function);
    execute format('grant execute on function %s to authenticated', v_function);
  end loop;
end;
$$;
