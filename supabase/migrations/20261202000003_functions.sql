-- Operations that touch several rows or move a state, each in one transaction.
-- docs/supabase.md › Functions. Single-row writes (entries, transfers, budgets, statements)
-- go straight through the Data API, checked by RLS and the triggers.
--
-- `start_fiscal_year` and `close_cycle` are security definer because they write columns users
-- cannot (`fiscal_years.state`, a cycle's closing columns); they check membership themselves.
-- The others are security invoker, so RLS applies.

-- Balance of a money account at the end of `p_as_of`: opening balance plus settled entries
-- (a card's entries settle into the account it is paid from), transfers and adjustments. The
-- same rule as `oeconomicae_analytics::balance`.
create function private.account_balance(p_account uuid, p_as_of date)
returns numeric
language sql
stable
set search_path = ''
as $$
  select a.opening_balance
    + coalesce((
        select sum(case e.flow when 'in' then e.settled_amount else -e.settled_amount end)
        from public.entries e
        join public.sections s on s.id = e.section_id
        join public.money_accounts m on m.id = s.means_account_id
        where coalesce(m.paid_from_account_id, m.id) = a.id and e.settled_at <= p_as_of
      ), 0)
    + coalesce((
        select sum(case when t.to_account_id = a.id then t.amount else -t.amount end)
        from public.transfers t
        where (t.to_account_id = a.id or t.from_account_id = a.id) and t.date <= p_as_of
      ), 0)
    + coalesce((
        select sum(j.amount) from public.adjustments j
        where j.account_id = a.id and j.date <= p_as_of
      ), 0)
  from public.money_accounts a
  where a.id = p_account
$$;
revoke all on function private.account_balance(uuid, date) from public, anon, authenticated;

-- Checks that the year's configuration is complete and consistent (the rules of
-- `Configuration::validate` and `FiscalYear::new`) and freezes it: the year starts operating.
create function public.start_fiscal_year(p_year uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_year public.fiscal_years;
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

  update public.fiscal_years set state = 'operating' where id = p_year;
end;
$$;
revoke all on function public.start_fiscal_year(uuid) from public, anon;
grant execute on function public.start_fiscal_year(uuid) to authenticated;

-- Creates fiscal year `p_label`, configuring, with a copy of `p_from`'s money accounts,
-- sections and templates (new ids, same references). Cycles are set afterwards; the first
-- must start the day after `p_from`'s last cycle.
create function public.copy_fiscal_year(p_from uuid, p_label integer)
returns uuid
language plpgsql
security invoker
set search_path = ''
as $$
declare
  v_household uuid;
  v_new uuid;
  v_accounts jsonb;
  v_sections jsonb;
begin
  select household_id into v_household from public.fiscal_years where id = p_from;
  if not found then
    raise exception 'fiscal year % not found', p_from using errcode = 'P0002';
  end if;
  insert into public.fiscal_years (household_id, label, copied_from)
  values (v_household, p_label, p_from)
  returning id into v_new;

  select coalesce(jsonb_object_agg(id, gen_random_uuid()), '{}') into v_accounts
  from public.money_accounts where fiscal_year_id = p_from;
  select coalesce(jsonb_object_agg(id, gen_random_uuid()), '{}') into v_sections
  from public.sections where fiscal_year_id = p_from;

  insert into public.money_accounts
    (id, household_id, fiscal_year_id, name, kind, closing_day, due_day, paid_from_account_id, opening_balance)
  select (v_accounts ->> id::text)::uuid, v_household, v_new, name, kind, closing_day, due_day,
    (v_accounts ->> paid_from_account_id::text)::uuid, opening_balance
  from public.money_accounts where fiscal_year_id = p_from;

  insert into public.sections
    (id, household_id, fiscal_year_id, name, position, display, direction, means_account_id,
     settlement, budget, installments_allowed)
  select (v_sections ->> id::text)::uuid, v_household, v_new, name, position, display, direction,
    (v_accounts ->> means_account_id::text)::uuid, settlement, budget, installments_allowed
  from public.sections where fiscal_year_id = p_from;

  insert into public.recurring_templates (household_id, fiscal_year_id, section_id, description, flow, estimated)
  select v_household, v_new, (v_sections ->> section_id::text)::uuid, description, flow, estimated
  from public.recurring_templates where fiscal_year_id = p_from;

  return v_new;
end;
$$;
revoke all on function public.copy_fiscal_year(uuid, integer) from public, anon;
grant execute on function public.copy_fiscal_year(uuid, integer) to authenticated;

-- Pays a card statement on `p_date`: settles each of its unsettled entries at its planned
-- (checked) amount, so they count in the paying checking account, and records the paid
-- amount (purchases minus refunds). Returns the paid amount.
create function public.pay_statement(p_statement uuid, p_date date)
returns numeric
language plpgsql
security invoker
set search_path = ''
as $$
declare
  v_statement public.statements;
  v_total numeric(14, 2);
begin
  select * into v_statement from public.statements where id = p_statement for update;
  if not found then
    raise exception 'statement % not found', p_statement using errcode = 'P0002';
  end if;
  if v_statement.paid_at is not null then
    raise exception 'statement % is already paid', p_statement;
  end if;

  update public.entries set settled_amount = planned, settled_at = p_date
  where statement_id = p_statement and settled_at is null;

  select coalesce(sum(case flow when 'out' then settled_amount else -settled_amount end), 0)
  into v_total
  from public.entries where statement_id = p_statement;
  if v_total < 0 then
    raise exception 'statement % has more refunds than purchases', p_statement;
  end if;

  update public.statements set paid_amount = v_total, paid_at = p_date where id = p_statement;
  return v_total;
end;
$$;
revoke all on function public.pay_statement(uuid, date) from public, anon;
grant execute on function public.pay_statement(uuid, date) to authenticated;

-- Closes a cycle: compares the computed balance of checking account `p_account` at the cycle's
-- end with the bank's. A difference needs `p_reason` and is recorded as an adjustment; without
-- a reason the cycle stays open. Earlier cycles must be closed first. Returns the difference.
create function public.close_cycle(
  p_cycle uuid,
  p_account uuid,
  p_bank_balance numeric,
  p_reason text default null
)
returns numeric
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_cycle public.cycles;
  v_state public.year_state;
  v_difference numeric(14, 2);
begin
  select * into v_cycle from public.cycles
  where id = p_cycle and household_id in (select private.user_household_ids())
  for update;
  if not found then
    raise exception 'cycle % not found', p_cycle using errcode = 'P0002';
  end if;
  if v_cycle.closed_at is not null then
    raise exception 'cycle % is already closed', p_cycle;
  end if;
  select state into v_state from public.fiscal_years where id = v_cycle.fiscal_year_id;
  if v_state <> 'operating' then
    raise exception 'cycles close only while their fiscal year is operating';
  end if;
  if exists (
    select 1 from public.cycles
    where fiscal_year_id = v_cycle.fiscal_year_id and start_date < v_cycle.start_date and closed_at is null
  ) then
    raise exception 'close the earlier cycles first';
  end if;
  if not exists (
    select 1 from public.money_accounts
    where id = p_account and fiscal_year_id = v_cycle.fiscal_year_id and kind = 'checking'
  ) then
    raise exception 'account % is not a checking account of this fiscal year', p_account;
  end if;

  v_difference := p_bank_balance - private.account_balance(p_account, v_cycle.end_date);
  if v_difference <> 0 then
    if p_reason is null or btrim(p_reason) = '' then
      raise exception 'the bank balance differs from the computed balance by %', v_difference
        using hint = 'Give a reason to record the difference as an adjustment.';
    end if;
    insert into public.adjustments (household_id, fiscal_year_id, account_id, date, amount, reason)
    values (v_cycle.household_id, v_cycle.fiscal_year_id, p_account, v_cycle.end_date, v_difference, p_reason);
  end if;

  update public.cycles
  set closed_at = now(), bank_account_id = p_account, bank_balance = p_bank_balance
  where id = p_cycle;
  return v_difference;
end;
$$;
revoke all on function public.close_cycle(uuid, uuid, numeric, text) from public, anon;
grant execute on function public.close_cycle(uuid, uuid, numeric, text) to authenticated;
