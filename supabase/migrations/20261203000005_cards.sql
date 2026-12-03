-- Cards (docs/sheets/gemini.md §3.2.3, §3.3): items checked against the statement, a statement
-- created with the purchases it collects, and an installment purchase created with its parcels,
-- each in one transaction. The engine decides which rows; these functions only write them.

-- An item checked against the card statement ("conferido").
alter table public.entries add column checked boolean not null default false;

-- The operation guard, as before, except that a card purchase not yet paid is not locked by its
-- purchase date (it is paid, and counts, in a later cycle). Its payment date still is.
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
  v_open_card boolean := false;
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
      and (v_old - '{settled_amount,settled_at,updated_at}'::text[])
        = (v_new - '{settled_amount,settled_at,updated_at}'::text[]);
  end if;

  -- A card purchase not yet paid is not locked by its purchase date: it counts in the cycle its
  -- statement is paid in, and checking that statement may correct it or move it to the next.
  if v_row ? 'statement_id' then
    select s.settlement = 'on_statement_payment' into v_open_card
    from public.sections s where s.id = (v_row ->> 'section_id')::uuid;
    v_open_card := coalesce(v_open_card, false)
      and (v_old is null or v_old ->> 'settled_at' is null)
      and (v_new is null or v_new ->> 'settled_at' is null);
  end if;

  if v_settling then
    if private.is_locked(v_household, (v_new ->> 'settled_at')::date) then
      raise exception 'settlement date % is in a closed cycle', v_new ->> 'settled_at';
    end if;
  else
    if v_new is not null and v_placement is not null and not exists (
      select 1 from public.cycles
      where fiscal_year_id = v_year and (v_new ->> v_placement)::date between start_date and end_date
    ) then
      raise exception 'date % is outside fiscal year %', v_new ->> v_placement, v_year;
    end if;
    foreach v_column in array case when v_open_card then '{}'::text[] else coalesce(tg_argv, '{}'::text[]) end loop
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



-- Creates statement `p_id` of card `p_card` and attaches the purchases `p_entries` (unattached
-- ones of the same year; the entries trigger checks each belongs to that card).
create function public.create_statement(
  p_id uuid,
  p_year uuid,
  p_card uuid,
  p_closing date,
  p_due date,
  p_entries uuid[]
)
returns void
language plpgsql
security invoker
set search_path = ''
as $$
declare
  v_household uuid;
begin
  select household_id into v_household from public.fiscal_years where id = p_year;
  if not found then
    raise exception 'fiscal year % not found', p_year using errcode = 'P0002';
  end if;
  insert into public.statements (id, household_id, fiscal_year_id, card_account_id, closing_date, due_date)
  values (p_id, v_household, p_year, p_card, p_closing, p_due);
  update public.entries set statement_id = p_id
  where id = any(coalesce(p_entries, '{}')) and fiscal_year_id = p_year and statement_id is null;
end;
$$;
revoke all on function public.create_statement(uuid, uuid, uuid, date, date, uuid[]) from public, anon;
grant execute on function public.create_statement(uuid, uuid, uuid, date, date, uuid[]) to authenticated;

-- Creates an installment purchase and its parcels: `p_plan` is one `installment_plans` row and
-- `p_parcels` its `entries` rows, as JSON.
create function public.create_installment_plan(p_plan jsonb, p_parcels jsonb)
returns void
language plpgsql
security invoker
set search_path = ''
as $$
begin
  if jsonb_typeof(p_parcels) is distinct from 'array' or jsonb_array_length(p_parcels) < 2 then
    raise exception 'an installment purchase needs its parcels' using errcode = '22023';
  end if;
  insert into public.installment_plans
    (id, household_id, fiscal_year_id, section_id, purchase_date, description, total, installment_count)
  select id, household_id, fiscal_year_id, section_id, purchase_date, description, total, installment_count
  from jsonb_populate_record(null::public.installment_plans, p_plan);
  insert into public.entries
    (id, household_id, fiscal_year_id, section_id, date, description, flow, planned, statement_id,
     installment_plan_id, installment_number, installment_count, checked)
  select id, household_id, fiscal_year_id, section_id, date, description, flow, planned, statement_id,
    installment_plan_id, installment_number, installment_count, coalesce(checked, false)
  from jsonb_populate_recordset(null::public.entries, p_parcels);
end;
$$;
revoke all on function public.create_installment_plan(jsonb, jsonb) from public, anon;
grant execute on function public.create_installment_plan(jsonb, jsonb) to authenticated;
