-- Reopening an operating fiscal year to adjust its configuration (decided by the owner on
-- 2026-12-05, docs/sheets/gemini.md §5):
--
-- * The owner reopens an operating year only during the calendar year of its label, and puts
--   it back in operation with `resume_fiscal_year`, which checks the configuration again.
-- * While it is reopened nothing is recorded (`guard_operation` takes only operating years).
-- * Nothing that was recorded is rewritten: an account the records use keeps everything but
--   its name; a section they use keeps everything but its name, position and display; neither
--   is deleted. Cycles stay as they are and new ones go after the last. Templates, and
--   accounts and sections nothing uses yet, change freely.

alter type public.year_state add value 'reopened' after 'operating';

-- True when a record of its fiscal year uses money account `p_account`: a transfer, an
-- adjustment, a card statement, a cycle closed against it, or an entry of a section that moves
-- it (the section's means or, for a card, the account the card is paid from).
create function private.account_in_use(p_account uuid)
returns boolean
language sql
stable
set search_path = ''
as $$
  select exists (select 1 from public.transfers where from_account_id = p_account)
    or exists (select 1 from public.transfers where to_account_id = p_account)
    or exists (select 1 from public.adjustments where account_id = p_account)
    or exists (select 1 from public.statements where card_account_id = p_account)
    or exists (select 1 from public.cycles where bank_account_id = p_account)
    or exists (
      select 1 from public.entries e
      join public.sections s on s.id = e.section_id
      join public.money_accounts m on m.id = s.means_account_id
      where m.id = p_account or m.paid_from_account_id = p_account
    )
$$;
revoke all on function private.account_in_use(uuid) from public, anon;
grant execute on function private.account_in_use(uuid) to authenticated;

-- True when a record uses section `p_section`: an entry, a budget or an installment purchase.
create function private.section_in_use(p_section uuid)
returns boolean
language sql
stable
set search_path = ''
as $$
  select exists (select 1 from public.entries where section_id = p_section)
    or exists (select 1 from public.budgets where section_id = p_section)
    or exists (select 1 from public.installment_plans where section_id = p_section)
$$;
revoke all on function private.section_in_use(uuid) from public, anon;
grant execute on function private.section_in_use(uuid) to authenticated;

-- Configuration (cycles, money accounts, sections, templates) changes freely while its fiscal
-- year is configuring, and within the limits above while it is reopened. The one exception is
-- `close_cycle` setting a cycle's closing columns, which users cannot write directly.
create or replace function private.guard_configuration()
returns trigger
language plpgsql
set search_path = ''
as $$
declare
  v_row jsonb := case when tg_op = 'DELETE' then to_jsonb(old) else to_jsonb(new) end;
  v_year uuid := (v_row ->> 'fiscal_year_id')::uuid;
  v_state public.year_state;
begin
  if tg_op = 'UPDATE' then
    if (to_jsonb(new) ->> 'fiscal_year_id') <> (to_jsonb(old) ->> 'fiscal_year_id')
      or new.household_id <> old.household_id then
      raise exception 'a row cannot move to another fiscal year or household';
    end if;
    if tg_table_name = 'cycles'
      and (to_jsonb(new) - '{closed_at,bank_account_id,bank_balance,updated_at}'::text[])
        = (to_jsonb(old) - '{closed_at,bank_account_id,bank_balance,updated_at}'::text[]) then
      return new;
    end if;
  end if;
  select state into v_state from public.fiscal_years where id = v_year;
  -- No year: it is being deleted and this row goes with it.
  if not found or v_state = 'configuring' then
    if tg_op = 'DELETE' then
      return old;
    end if;
    return new;
  end if;
  if v_state::text <> 'reopened' then
    raise exception 'the configuration of fiscal year % is frozen (%)', v_year, v_state
      using hint = 'The owner can reopen it during the year of its label, or adjust next year''s copy.';
  end if;

  if tg_table_name = 'cycles' then
    if tg_op <> 'INSERT' or exists (
      select 1 from public.cycles
      where fiscal_year_id = v_year and id <> new.id and end_date >= new.start_date
    ) then
      raise exception 'a reopened fiscal year keeps its cycles; new ones go after the last';
    end if;
  elsif tg_table_name = 'money_accounts' and tg_op <> 'INSERT' and private.account_in_use(old.id) then
    if tg_op = 'DELETE'
      or (to_jsonb(new) - '{name,updated_at}'::text[]) <> (to_jsonb(old) - '{name,updated_at}'::text[]) then
      raise exception 'money account % is in use: while the year is reopened only its name changes',
        old.name;
    end if;
  elsif tg_table_name = 'sections' and tg_op <> 'INSERT' and private.section_in_use(old.id) then
    if tg_op = 'DELETE'
      or (to_jsonb(new) - '{name,position,display,updated_at}'::text[])
        <> (to_jsonb(old) - '{name,position,display,updated_at}'::text[]) then
      raise exception 'section % is in use: while the year is reopened only its name, position and display change',
        old.name;
    end if;
  end if;
  if tg_op = 'DELETE' then
    return old;
  end if;
  return new;
end;
$$;

-- What `start_fiscal_year` checks of a year's own configuration, for `resume_fiscal_year`.
create function private.check_year_configuration(p_year uuid, p_label integer)
returns void
language plpgsql
stable
set search_path = ''
as $$
begin
  if not exists (select 1 from public.cycles where fiscal_year_id = p_year) then
    raise exception 'fiscal year % has no cycles', p_label;
  end if;
  if exists (
    select 1 from (
      select start_date, lag(end_date) over (order by start_date) as previous_end
      from public.cycles where fiscal_year_id = p_year
    ) c
    where c.previous_end is not null and c.start_date <> c.previous_end + 1
  ) then
    raise exception 'the cycles of fiscal year % leave a gap', p_label;
  end if;
  if not exists (select 1 from public.money_accounts where fiscal_year_id = p_year and kind = 'checking') then
    raise exception 'fiscal year % has no checking account', p_label;
  end if;
  if exists (
    select 1 from public.money_accounts c
    join public.money_accounts p on p.id = c.paid_from_account_id
    where c.fiscal_year_id = p_year and p.kind <> 'checking'
  ) then
    raise exception 'a card must be paid from a checking account';
  end if;
  if not exists (select 1 from public.sections where fiscal_year_id = p_year) then
    raise exception 'fiscal year % has no sections', p_label;
  end if;
  if exists (
    select 1 from public.sections s
    join public.money_accounts m on m.id = s.means_account_id
    where s.fiscal_year_id = p_year and (s.settlement = 'on_statement_payment') <> (m.kind = 'card')
  ) then
    raise exception 'a section settles on statement payment exactly when its means is a card';
  end if;
  if exists (
    select 1 from public.sections s
    join public.money_accounts m on m.id = s.means_account_id
    where s.fiscal_year_id = p_year and s.installments_allowed and m.kind <> 'card'
  ) then
    raise exception 'only card sections take installments';
  end if;
  if exists (
    select 1 from public.recurring_templates t
    join public.sections s on s.id = t.section_id
    where t.fiscal_year_id = p_year and s.direction <> 'both' and s.direction::text <> t.flow::text
  ) then
    raise exception 'a recurring template''s flow is not allowed by its section';
  end if;
end;
$$;
revoke all on function private.check_year_configuration(uuid, integer) from public, anon;
grant execute on function private.check_year_configuration(uuid, integer) to authenticated;

-- Reopens operating fiscal year `p_year` to adjust its configuration. Only during the calendar
-- year of its label, in Brazil's official time (the app is for Brazilian households); only the
-- owner (the `fiscal_years_access` trigger).
create function public.reopen_fiscal_year(p_year uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_year public.fiscal_years;
  v_today date := (now() at time zone 'America/Sao_Paulo')::date;
begin
  select * into v_year from public.fiscal_years
  where id = p_year and household_id in (select private.user_household_ids())
  for update;
  if not found then
    raise exception 'fiscal year % not found', p_year using errcode = 'P0002';
  end if;
  if v_year.state <> 'operating' then
    raise exception 'fiscal year % is %, only an operating year reopens', v_year.label, v_year.state;
  end if;
  if v_year.label <> extract(year from v_today)::integer then
    raise exception 'fiscal year % reopens only during %', v_year.label, v_year.label;
  end if;
  update public.fiscal_years set state = 'reopened' where id = p_year;
end;
$$;
revoke all on function public.reopen_fiscal_year(uuid) from public, anon;
grant execute on function public.reopen_fiscal_year(uuid) to authenticated;

-- Checks the adjusted configuration of reopened fiscal year `p_year` and puts it back in
-- operation. Nothing is carried from the previous year again: that happened when it started.
create function public.resume_fiscal_year(p_year uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_year public.fiscal_years;
begin
  select * into v_year from public.fiscal_years
  where id = p_year and household_id in (select private.user_household_ids())
  for update;
  if not found then
    raise exception 'fiscal year % not found', p_year using errcode = 'P0002';
  end if;
  if v_year.state::text <> 'reopened' then
    raise exception 'fiscal year % is %, only a reopened year resumes', v_year.label, v_year.state;
  end if;
  perform private.check_year_configuration(p_year, v_year.label);
  update public.fiscal_years set state = 'operating' where id = p_year;
end;
$$;
revoke all on function public.resume_fiscal_year(uuid) from public, anon;
grant execute on function public.resume_fiscal_year(uuid) to authenticated;

-- Replaces the cycles of fiscal year `p_year` while it is configuring. A reopened year keeps
-- its cycles: each must be in `p_cycles` with the same dates, and only the others, after the
-- last, are added. Otherwise the configuration guard refuses.
create or replace function public.set_fiscal_year_cycles(p_year uuid, p_cycles jsonb)
returns void
language plpgsql
security invoker
set search_path = ''
as $$
declare
  v_household uuid;
  v_state public.year_state;
begin
  select household_id, state into v_household, v_state from public.fiscal_years where id = p_year for update;
  if not found then
    raise exception 'fiscal year % not found', p_year using errcode = 'P0002';
  end if;
  if v_state::text <> 'reopened' then
    delete from public.cycles where fiscal_year_id = p_year;
    perform private.insert_cycles(v_household, p_year, p_cycles);
    return;
  end if;
  if jsonb_typeof(p_cycles) is distinct from 'array' then
    raise exception 'cycles are an array' using errcode = '22023';
  end if;
  if exists (
    select 1 from public.cycles c
    where c.fiscal_year_id = p_year and not exists (
      select 1 from jsonb_array_elements(p_cycles) n
      where (n ->> 'start_date')::date = c.start_date and (n ->> 'end_date')::date = c.end_date
    )
  ) then
    raise exception 'a reopened fiscal year keeps its cycles; new ones go after the last';
  end if;
  insert into public.cycles (id, household_id, fiscal_year_id, start_date, end_date)
  select (n ->> 'id')::uuid, v_household, p_year, (n ->> 'start_date')::date, (n ->> 'end_date')::date
  from jsonb_array_elements(p_cycles) n
  where not exists (
    select 1 from public.cycles c
    where c.fiscal_year_id = p_year
      and c.start_date = (n ->> 'start_date')::date and c.end_date = (n ->> 'end_date')::date
  )
  order by (n ->> 'start_date')::date;
end;
$$;
