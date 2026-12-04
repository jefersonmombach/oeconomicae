-- The year boundary (docs/gaps.md G21; decided by the owner on 2026-12-04):
--
-- * A card purchase lives in the fiscal year it is paid in. A year therefore also takes card
--   purchases dated in its lead-in, the two months before its first cycle
--   (`oeconomicae_time::FiscalYear::lead_in_start`).
-- * When a year copied from another starts, every cycle of the other must be closed and its
--   card purchases paid. Each money account copied from it opens with the balance its origin
--   closed with (no typing), and the parcels of its installment purchases that are paid later
--   are carried in as a continuation of the purchase. The engine computes those parcels and
--   `start_fiscal_year` writes them, in one transaction, and checks none is missing.

-- Lineage: the row of the previous year a copied money account or section came from.
alter table public.money_accounts
  add column copied_from uuid references public.money_accounts (id) on delete set null,
  add unique (fiscal_year_id, copied_from);
alter table public.sections
  add column copied_from uuid references public.sections (id) on delete set null,
  add unique (fiscal_year_id, copied_from);
create index money_accounts_copied_from_idx on public.money_accounts (copied_from);
create index sections_copied_from_idx on public.sections (copied_from);

-- The installment purchase of the previous year a carried one continues. Written only by
-- `start_fiscal_year`: users do not get this column (grants below).
alter table public.installment_plans
  add column continues uuid references public.installment_plans (id) on delete set null,
  add unique (fiscal_year_id, continues);
create index installment_plans_continues_idx on public.installment_plans (continues);
revoke insert, update on public.installment_plans from authenticated;
grant insert (id, household_id, fiscal_year_id, section_id, purchase_date, description, total, installment_count)
  on public.installment_plans to authenticated;
grant update (section_id, purchase_date, description, total, installment_count)
  on public.installment_plans to authenticated;

-- A copied row comes from a row of the year its own fiscal year was copied from.
create function private.check_origin()
returns trigger
language plpgsql
set search_path = ''
as $$
declare
  v_ok boolean;
begin
  if new.copied_from is null then
    return new;
  end if;
  execute format(
    'select exists (select 1 from public.%I o join public.fiscal_years y on y.copied_from = o.fiscal_year_id
       where o.id = $1 and y.id = $2)', tg_table_name)
    into v_ok using new.copied_from, new.fiscal_year_id;
  if not v_ok then
    raise exception 'a row is copied only from the fiscal year its own year was copied from';
  end if;
  return new;
end;
$$;
create trigger money_accounts_origin before insert or update of copied_from on public.money_accounts
  for each row execute function private.check_origin();
create trigger sections_origin before insert or update of copied_from on public.sections
  for each row execute function private.check_origin();

-- True when `p_date` is in the lead-in of fiscal year `p_year`: the two months before its first
-- cycle. A card purchase made then is paid in that year.
create function private.in_lead_in(p_year uuid, p_date date)
returns boolean
language sql
stable
set search_path = ''
as $$
  select coalesce(p_date < min(start_date) and p_date >= (min(start_date) - interval '2 months')::date, false)
  from public.cycles where fiscal_year_id = p_year
$$;

-- The operation guard, as before, except that a card purchase may be dated in the year's
-- lead-in, and that a carried installment purchase is neither placed nor locked by its purchase
-- date (made in an earlier year; its parcels still are).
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
      and (v_old - '{settled_amount,settled_at,updated_at}'::text[])
        = (v_new - '{settled_amount,settled_at,updated_at}'::text[]);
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

-- An installment purchase made late in a year keeps only the parcels paid in it (at least one);
-- the rest are carried into the next year when it starts.
create or replace function public.create_installment_plan(p_plan jsonb, p_parcels jsonb)
returns void
language plpgsql
security invoker
set search_path = ''
as $$
begin
  if jsonb_typeof(p_parcels) is distinct from 'array' or jsonb_array_length(p_parcels) < 1 then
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

-- The copy now records where each money account and section came from.
create or replace function public.copy_fiscal_year(p_from uuid, p_year uuid, p_label integer, p_cycles jsonb)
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
    (id, household_id, fiscal_year_id, name, kind, closing_day, due_day, paid_from_account_id,
     opening_balance, copied_from)
  select (v_accounts ->> id::text)::uuid, v_household, p_year, name, kind, closing_day, due_day,
    (v_accounts ->> paid_from_account_id::text)::uuid, opening_balance, id
  from public.money_accounts where fiscal_year_id = p_from;

  insert into public.sections
    (id, household_id, fiscal_year_id, name, position, display, direction, means_account_id,
     settlement, budget, installments_allowed, copied_from)
  select (v_sections ->> id::text)::uuid, v_household, p_year, name, position, display, direction,
    (v_accounts ->> means_account_id::text)::uuid, settlement, budget, installments_allowed, id
  from public.sections where fiscal_year_id = p_from;

  insert into public.recurring_templates (household_id, fiscal_year_id, section_id, description, flow, estimated)
  select v_household, p_year, (v_sections ->> section_id::text)::uuid, description, flow, estimated
  from public.recurring_templates where fiscal_year_id = p_from;
end;
$$;

-- Starting a year now also carries what comes from the year it was copied from: `p_plans` are
-- the carried installment purchases (rows with `continues`) and `p_parcels` their parcels.
drop function public.start_fiscal_year(uuid);
create function public.start_fiscal_year(p_year uuid, p_plans jsonb default '[]', p_parcels jsonb default '[]')
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_year public.fiscal_years;
  v_previous_label integer;
  v_previous_end date;
begin
  select * into v_year from public.fiscal_years
  where id = p_year and household_id in (select private.user_household_ids())
  for update;
  if not found then
    raise exception 'fiscal year % not found', p_year using errcode = 'P0002';
  end if;
  if v_year.state <> 'configuring' then
    raise exception 'fiscal year % is already %', v_year.label, v_year.state;
  end if;

  if not exists (select 1 from public.cycles where fiscal_year_id = p_year) then
    raise exception 'fiscal year % has no cycles', v_year.label;
  end if;
  if exists (
    select 1 from (
      select start_date, lag(end_date) over (order by start_date) as previous_end
      from public.cycles where fiscal_year_id = p_year
    ) c
    where c.previous_end is not null and c.start_date <> c.previous_end + 1
  ) then
    raise exception 'the cycles of fiscal year % leave a gap', v_year.label;
  end if;
  if v_year.copied_from is not null then
    select label into v_previous_label from public.fiscal_years where id = v_year.copied_from;
    select max(end_date) into v_previous_end from public.cycles where fiscal_year_id = v_year.copied_from;
    if v_previous_end is not null
      and (select min(start_date) from public.cycles where fiscal_year_id = p_year) <> v_previous_end + 1 then
      raise exception 'fiscal year % must start on %, the day after the year it was copied from', v_year.label, v_previous_end + 1;
    end if;
  end if;

  if not exists (select 1 from public.money_accounts where fiscal_year_id = p_year and kind = 'checking') then
    raise exception 'fiscal year % has no checking account', v_year.label;
  end if;
  if exists (
    select 1 from public.money_accounts c
    join public.money_accounts p on p.id = c.paid_from_account_id
    where c.fiscal_year_id = p_year and p.kind <> 'checking'
  ) then
    raise exception 'a card must be paid from a checking account';
  end if;

  if not exists (select 1 from public.sections where fiscal_year_id = p_year) then
    raise exception 'fiscal year % has no sections', v_year.label;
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

  -- What the previous year hands over: its closing balances.
  if v_year.copied_from is not null then
    if v_previous_end is null or exists (
      select 1 from public.cycles where fiscal_year_id = v_year.copied_from and closed_at is null
    ) then
      raise exception 'every cycle of fiscal year % must be closed first: the opening balances come from its closing',
        v_previous_label;
    end if;
    if exists (
      select 1 from public.entries e
      join public.sections s on s.id = e.section_id
      where e.fiscal_year_id = v_year.copied_from and s.settlement = 'on_statement_payment'
        and e.settled_at is null
    ) then
      raise exception 'fiscal year % has card purchases not paid yet', v_previous_label;
    end if;
    if exists (
      select 1 from public.money_accounts p
      where p.fiscal_year_id = v_year.copied_from
        and private.account_balance(p.id, v_previous_end) <> 0
        and not exists (
          select 1 from public.money_accounts c where c.fiscal_year_id = p_year and c.copied_from = p.id
        )
    ) then
      raise exception 'an account of fiscal year % ends with a balance but is not in fiscal year %',
        v_previous_label, v_year.label;
    end if;
    update public.money_accounts c
    set opening_balance = private.account_balance(c.copied_from, v_previous_end)
    where c.fiscal_year_id = p_year and c.copied_from is not null;
  end if;

  update public.fiscal_years set state = 'operating' where id = p_year;

  -- And the parcels paid from now on of its installment purchases.
  if jsonb_typeof(p_plans) is distinct from 'array' or jsonb_typeof(p_parcels) is distinct from 'array' then
    raise exception 'carried installments are arrays' using errcode = '22023';
  end if;
  insert into public.installment_plans
    (id, household_id, fiscal_year_id, section_id, purchase_date, description, total, installment_count,
     continues)
  select id, v_year.household_id, p_year, section_id, purchase_date, description, total, installment_count,
    continues
  from jsonb_populate_recordset(null::public.installment_plans, p_plans);
  insert into public.entries
    (id, household_id, fiscal_year_id, section_id, date, description, flow, planned,
     installment_plan_id, installment_number, installment_count)
  select id, v_year.household_id, p_year, section_id, date, description, flow, planned,
    installment_plan_id, installment_number, installment_count
  from jsonb_populate_recordset(null::public.entries, p_parcels);

  if exists (
    select 1 from public.installment_plans c
    where c.fiscal_year_id = p_year and c.continues is not null
      and (v_year.copied_from is null or not exists (
        select 1 from public.installment_plans p
        where p.id = c.continues and p.fiscal_year_id = v_year.copied_from
          and p.installment_count = c.installment_count and p.total = c.total
      ))
  ) then
    raise exception 'a carried installment purchase continues one of the year this one was copied from';
  end if;
  if exists (
    select 1 from public.installment_plans p
    where p.fiscal_year_id = v_year.copied_from
      and (select max(e.installment_number) from public.entries e where e.installment_plan_id = p.id)
        < p.installment_count
      and not exists (
        select 1 from public.installment_plans c
        where c.fiscal_year_id = p_year and c.continues = p.id
          and (select min(e.installment_number) from public.entries e where e.installment_plan_id = c.id)
            = (select max(e.installment_number) from public.entries e where e.installment_plan_id = p.id) + 1
      )
  ) then
    raise exception 'an installment purchase of fiscal year % has parcels left that are not carried',
      v_previous_label;
  end if;
end;
$$;
revoke all on function public.start_fiscal_year(uuid, jsonb, jsonb) from public, anon;
grant execute on function public.start_fiscal_year(uuid, jsonb, jsonb) to authenticated;
