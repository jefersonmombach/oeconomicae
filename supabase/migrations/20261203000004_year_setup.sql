-- Creating a fiscal year, replacing its cycles and copying it to the next year, each in one
-- transaction, so a year the app creates always has its cycles (docs/supabase.md › Functions).
-- Ids come from the client, which checks every row with the model before writing it.
-- Security invoker: RLS, the column grants and the configuration guard apply as for any write.

-- Inserts the cycles in `p_cycles`, a non-empty JSON array of {id, start_date, end_date}.
-- Overlaps with other years are refused by the exclusion constraint; gaps inside the year by
-- `start_fiscal_year`.
create function private.insert_cycles(p_household uuid, p_year uuid, p_cycles jsonb)
returns void
language plpgsql
security invoker
set search_path = ''
as $$
begin
  if jsonb_typeof(p_cycles) is distinct from 'array' or jsonb_array_length(p_cycles) = 0 then
    raise exception 'a fiscal year needs at least one cycle' using errcode = '22023';
  end if;
  insert into public.cycles (id, household_id, fiscal_year_id, start_date, end_date)
  select (c ->> 'id')::uuid, p_household, p_year, (c ->> 'start_date')::date, (c ->> 'end_date')::date
  from jsonb_array_elements(p_cycles) as c;
end;
$$;
revoke all on function private.insert_cycles(uuid, uuid, jsonb) from public, anon;
grant execute on function private.insert_cycles(uuid, uuid, jsonb) to authenticated;

-- Creates fiscal year `p_label` of `p_household`, configuring, with id `p_year` and its cycles.
create function public.create_fiscal_year(p_household uuid, p_year uuid, p_label integer, p_cycles jsonb)
returns void
language plpgsql
security invoker
set search_path = ''
as $$
begin
  insert into public.fiscal_years (id, household_id, label) values (p_year, p_household, p_label);
  perform private.insert_cycles(p_household, p_year, p_cycles);
end;
$$;
revoke all on function public.create_fiscal_year(uuid, uuid, integer, jsonb) from public, anon;
grant execute on function public.create_fiscal_year(uuid, uuid, integer, jsonb) to authenticated;

-- Replaces the cycles of fiscal year `p_year` (only while it is configuring: the configuration
-- guard refuses otherwise).
create function public.set_fiscal_year_cycles(p_year uuid, p_cycles jsonb)
returns void
language plpgsql
security invoker
set search_path = ''
as $$
declare
  v_household uuid;
begin
  select household_id into v_household from public.fiscal_years where id = p_year for update;
  if not found then
    raise exception 'fiscal year % not found', p_year using errcode = 'P0002';
  end if;
  delete from public.cycles where fiscal_year_id = p_year;
  perform private.insert_cycles(v_household, p_year, p_cycles);
end;
$$;
revoke all on function public.set_fiscal_year_cycles(uuid, jsonb) from public, anon;
grant execute on function public.set_fiscal_year_cycles(uuid, jsonb) to authenticated;

-- The copy now takes the new year's id and cycles, so it is born complete.
drop function public.copy_fiscal_year(uuid, integer);

-- Creates fiscal year `p_label` with id `p_year` and cycles `p_cycles`, configuring, with a copy
-- of `p_from`'s money accounts, sections and templates (new ids, same references). Its first
-- cycle must start the day after `p_from`'s last; `start_fiscal_year` checks that.
create function public.copy_fiscal_year(p_from uuid, p_year uuid, p_label integer, p_cycles jsonb)
returns void
language plpgsql
security invoker
set search_path = ''
as $$
declare
  v_household uuid;
  v_accounts jsonb;
  v_sections jsonb;
begin
  select household_id into v_household from public.fiscal_years where id = p_from;
  if not found then
    raise exception 'fiscal year % not found', p_from using errcode = 'P0002';
  end if;
  insert into public.fiscal_years (id, household_id, label, copied_from)
  values (p_year, v_household, p_label, p_from);
  perform private.insert_cycles(v_household, p_year, p_cycles);

  select coalesce(jsonb_object_agg(id, gen_random_uuid()), '{}') into v_accounts
  from public.money_accounts where fiscal_year_id = p_from;
  select coalesce(jsonb_object_agg(id, gen_random_uuid()), '{}') into v_sections
  from public.sections where fiscal_year_id = p_from;

  insert into public.money_accounts
    (id, household_id, fiscal_year_id, name, kind, closing_day, due_day, paid_from_account_id, opening_balance)
  select (v_accounts ->> id::text)::uuid, v_household, p_year, name, kind, closing_day, due_day,
    (v_accounts ->> paid_from_account_id::text)::uuid, opening_balance
  from public.money_accounts where fiscal_year_id = p_from;

  insert into public.sections
    (id, household_id, fiscal_year_id, name, position, display, direction, means_account_id,
     settlement, budget, installments_allowed)
  select (v_sections ->> id::text)::uuid, v_household, p_year, name, position, display, direction,
    (v_accounts ->> means_account_id::text)::uuid, settlement, budget, installments_allowed
  from public.sections where fiscal_year_id = p_from;

  insert into public.recurring_templates (household_id, fiscal_year_id, section_id, description, flow, estimated)
  select v_household, p_year, (v_sections ->> section_id::text)::uuid, description, flow, estimated
  from public.recurring_templates where fiscal_year_id = p_from;
end;
$$;
revoke all on function public.copy_fiscal_year(uuid, uuid, integer, jsonb) from public, anon;
grant execute on function public.copy_fiscal_year(uuid, uuid, integer, jsonb) to authenticated;
