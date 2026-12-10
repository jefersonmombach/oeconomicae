-- While a reopened fiscal year's first cycle is open, the owner corrects the typed opening
-- balance of an account that already has records (decided by the owner on 2026-12-10,
-- docs/sheets/gemini.md §5). Balances are computed, so no record changes; once the first cycle
-- closes, its close has checked the balance against the bank and the opening balance is locked
-- again. An account copied from the previous year opens with that year's closing and keeps it.

-- As in 0010, except for the opening balance above.
create or replace function private.guard_configuration()
returns trigger
language plpgsql
set search_path = ''
as $$
declare
  v_row jsonb := case when tg_op = 'DELETE' then to_jsonb(old) else to_jsonb(new) end;
  v_year uuid := (v_row ->> 'fiscal_year_id')::uuid;
  v_state public.year_state;
  v_free text[] := '{name,updated_at}';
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
    if old.copied_from is null and not exists (
      select 1 from public.cycles
      where fiscal_year_id = v_year and closed_at is not null
        and start_date = (select min(start_date) from public.cycles where fiscal_year_id = v_year)
    ) then
      v_free := v_free || '{opening_balance}'::text[];
    end if;
    if tg_op = 'DELETE' or (to_jsonb(new) - v_free) <> (to_jsonb(old) - v_free) then
      raise exception 'money account % is in use: while the year is reopened only its name changes, and its typed opening balance while the first cycle is open',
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
