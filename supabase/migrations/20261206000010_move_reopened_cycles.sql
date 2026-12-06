-- A reopened fiscal year's open cycles change their dates (decided by the owner on 2026-12-06,
-- docs/sheets/gemini.md §5). Each cycle keeps its id, so its budgets stay with it; a record
-- belongs to the cycle its date falls in. What stays:
--
-- * a closed cycle keeps its dates (its records are locked);
-- * the year starts on the same day and does not end earlier, so every record stays inside it;
-- * no cycle is removed; new ones go after the last; the cycles stay contiguous.

-- Moving the day between two cycles shrinks one and grows the other: the overlap check waits
-- for the end of the transaction when `set_fiscal_year_cycles` asks it to.
alter table public.cycles drop constraint cycles_household_id_daterange_excl;
alter table public.cycles add constraint cycles_household_id_daterange_excl
  exclude using gist (household_id with =, daterange(start_date, end_date, '[]') with &&)
  deferrable initially immediate;

-- As in 0008, except that a reopened year's open cycles change their dates, but not the first
-- day of the year.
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
      using hint = 'The owner can reopen it until its last cycle ends, or adjust next year''s copy.';
  end if;

  if tg_table_name = 'cycles' then
    if tg_op = 'DELETE' then
      raise exception 'a reopened fiscal year keeps its cycles; new ones go after the last';
    elsif tg_op = 'INSERT' then
      if exists (
        select 1 from public.cycles
        where fiscal_year_id = v_year and id <> new.id and end_date >= new.start_date
      ) then
        raise exception 'a reopened fiscal year keeps its cycles; new ones go after the last';
      end if;
    else
      if old.closed_at is not null then
        raise exception 'cycle % is closed: its dates do not change', old.id;
      end if;
      if new.start_date <> old.start_date and not exists (
        select 1 from public.cycles
        where fiscal_year_id = v_year and id <> old.id and start_date < old.start_date
      ) then
        raise exception 'a reopened fiscal year starts on the same day';
      end if;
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

-- Replaces the cycles of fiscal year `p_year` while it is configuring. A reopened year keeps
-- each of its cycles (by id) in `p_cycles`, with other dates unless it is closed, starts on the
-- same day and does not end earlier; the cycles without an id it has are added after the last.
create or replace function public.set_fiscal_year_cycles(p_year uuid, p_cycles jsonb)
returns void
language plpgsql
security invoker
set search_path = ''
as $$
declare
  v_household uuid;
  v_state public.year_state;
  v_start date;
  v_end date;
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
      select 1 from jsonb_array_elements(p_cycles) n where (n ->> 'id')::uuid = c.id
    )
  ) then
    raise exception 'a reopened fiscal year keeps its cycles; new ones go after the last';
  end if;
  if exists (
    select 1 from public.cycles c
    join jsonb_array_elements(p_cycles) n on (n ->> 'id')::uuid = c.id
    where c.fiscal_year_id = p_year and c.closed_at is not null
      and ((n ->> 'start_date')::date <> c.start_date or (n ->> 'end_date')::date <> c.end_date)
  ) then
    raise exception 'a closed cycle keeps its dates';
  end if;
  select min(start_date), max(end_date) into v_start, v_end from public.cycles where fiscal_year_id = p_year;
  if (select min((n ->> 'start_date')::date) from jsonb_array_elements(p_cycles) n) <> v_start
    or (select max((n ->> 'end_date')::date) from jsonb_array_elements(p_cycles) n) < v_end then
    raise exception 'a reopened fiscal year starts on the same day and does not end earlier';
  end if;

  set constraints public.cycles_household_id_daterange_excl deferred;
  update public.cycles c
  set start_date = (n ->> 'start_date')::date, end_date = (n ->> 'end_date')::date
  from jsonb_array_elements(p_cycles) n
  where (n ->> 'id')::uuid = c.id and c.fiscal_year_id = p_year
    and ((n ->> 'start_date')::date <> c.start_date or (n ->> 'end_date')::date <> c.end_date);
  insert into public.cycles (id, household_id, fiscal_year_id, start_date, end_date)
  select (n ->> 'id')::uuid, v_household, p_year, (n ->> 'start_date')::date, (n ->> 'end_date')::date
  from jsonb_array_elements(p_cycles) n
  where not exists (select 1 from public.cycles c where c.id = (n ->> 'id')::uuid)
  order by (n ->> 'start_date')::date;
  set constraints public.cycles_household_id_daterange_excl immediate;
  if exists (
    select 1 from (
      select start_date, lag(end_date) over (order by start_date) as previous_end
      from public.cycles where fiscal_year_id = p_year
    ) c
    where c.previous_end is not null and c.start_date <> c.previous_end + 1
  ) then
    raise exception 'the cycles of fiscal year % leave a gap', p_year;
  end if;
end;
$$;

-- As in 0008, and also: no record is dated after the year's last cycle, and a later year of
-- the household starts the day after it ends. A change made to the cycles row by row (not
-- through `set_fiscal_year_cycles`) is caught here.
create or replace function public.resume_fiscal_year(p_year uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_year public.fiscal_years;
  v_end date;
  v_next date;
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
  select max(end_date) into v_end from public.cycles where fiscal_year_id = p_year;
  if exists (select 1 from public.entries where fiscal_year_id = p_year and date > v_end)
    or exists (select 1 from public.transfers where fiscal_year_id = p_year and date > v_end)
    or exists (select 1 from public.adjustments where fiscal_year_id = p_year and date > v_end)
    or exists (select 1 from public.installment_plans where fiscal_year_id = p_year and purchase_date > v_end) then
    raise exception 'fiscal year % has records after its last cycle ends on %', v_year.label, v_end;
  end if;
  select min(c.start_date) into v_next
  from public.cycles c join public.fiscal_years y on y.id = c.fiscal_year_id
  where y.household_id = v_year.household_id and y.label > v_year.label;
  if v_next is not null and v_next <> v_end + 1 then
    raise exception 'fiscal year % must end the day before the next one starts (%)', v_year.label, v_next;
  end if;
  update public.fiscal_years set state = 'operating' where id = p_year;
end;
$$;
