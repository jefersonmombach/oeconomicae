-- A record belongs to the cycle it is recorded in, not to the cycle its date falls in (decided
-- by the owner on 2026-12-06, docs/sheets/gemini.md §5). Entries, transfers, adjustments and
-- card statements carry their cycle; a card purchase on a statement is in the statement's
-- cycle. Dates only inform: any day goes. So:
--
-- * a closed cycle locks the records in it (by cycle, no longer by date);
-- * a balance sums the records of a cycle and the ones before (`account_balance`);
-- * a reopened year's cycles may end earlier: no record falls outside them.
--
-- Existing records go in the cycle the old rule gave them: their date's cycle; for a card
-- purchase its statement's (the cycle of its due date), or before one, the cycle after its
-- date's (the first for one from before the year).

-- The cycle of the year that holds `p_date`, else the nearest one by start.
create function private.cycle_holding(p_year uuid, p_date date)
returns uuid
language sql
stable
set search_path = ''
as $$
  select id from public.cycles
  where fiscal_year_id = p_year
  order by (p_date between start_date and end_date) desc, abs(p_date - start_date)
  limit 1
$$;

alter table public.statements add column cycle_id uuid;
alter table public.entries add column cycle_id uuid;
alter table public.transfers add column cycle_id uuid;
alter table public.adjustments add column cycle_id uuid;

-- The guards and audit would refuse or log the backfill (closed cycles, reopened years).
alter table public.statements disable trigger user;
alter table public.entries disable trigger user;
alter table public.transfers disable trigger user;
alter table public.adjustments disable trigger user;

update public.statements set cycle_id = private.cycle_holding(fiscal_year_id, due_date);
update public.transfers set cycle_id = private.cycle_holding(fiscal_year_id, date);
update public.adjustments set cycle_id = private.cycle_holding(fiscal_year_id, date);
update public.entries e set cycle_id = case
  when e.statement_id is not null then
    (select s.cycle_id from public.statements s where s.id = e.statement_id)
  when (select s.settlement from public.sections s where s.id = e.section_id) = 'on_statement_payment' then
    coalesce(
      (select c.id from public.cycles c
       where c.fiscal_year_id = e.fiscal_year_id and c.start_date > e.date
       order by c.start_date limit 1),
      (select c.id from public.cycles c
       where c.fiscal_year_id = e.fiscal_year_id order by c.start_date desc limit 1))
  else private.cycle_holding(e.fiscal_year_id, e.date)
end;

alter table public.statements enable trigger user;
alter table public.entries enable trigger user;
alter table public.transfers enable trigger user;
alter table public.adjustments enable trigger user;
drop function private.cycle_holding(uuid, date);

alter table public.statements
  alter column cycle_id set not null,
  add foreign key (cycle_id, fiscal_year_id) references public.cycles (id, fiscal_year_id),
  add unique (card_account_id, cycle_id);
alter table public.entries
  alter column cycle_id set not null,
  add foreign key (cycle_id, fiscal_year_id) references public.cycles (id, fiscal_year_id);
alter table public.transfers
  alter column cycle_id set not null,
  add foreign key (cycle_id, fiscal_year_id) references public.cycles (id, fiscal_year_id);
alter table public.adjustments
  alter column cycle_id set not null,
  add foreign key (cycle_id, fiscal_year_id) references public.cycles (id, fiscal_year_id);
create index statements_cycle_id_idx on public.statements (cycle_id);
create index entries_cycle_id_idx on public.entries (cycle_id);
create index transfers_cycle_id_idx on public.transfers (cycle_id);
create index adjustments_cycle_id_idx on public.adjustments (cycle_id);
comment on column public.entries.date is 'Informative (the purchase date for card entries); the cycle is cycle_id.';

-- Records change only while their fiscal year is operating, and never in a closed cycle: a
-- change touching a record of a closed cycle (or moving one into it) is refused.
create or replace function private.guard_operation()
returns trigger
language plpgsql
set search_path = ''
as $$
declare
  v_old jsonb := case when tg_op <> 'INSERT' then to_jsonb(old) end;
  v_new jsonb := case when tg_op <> 'DELETE' then to_jsonb(new) end;
  v_row jsonb := coalesce(v_new, v_old);
  v_year uuid := (v_row ->> 'fiscal_year_id')::uuid;
  v_state public.year_state;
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

  if v_row ? 'cycle_id' then
    foreach v_cycle in array array[(v_old ->> 'cycle_id')::uuid, (v_new ->> 'cycle_id')::uuid] loop
      if exists (select 1 from public.cycles where id = v_cycle and closed_at is not null) then
        raise exception 'cycle % is closed: its records do not change', v_cycle;
      end if;
    end loop;
  end if;

  if tg_op = 'DELETE' then
    return old;
  end if;
  return new;
end;
$$;

-- No placement by date any more.
drop trigger installment_plans_guard on public.installment_plans;
create trigger installment_plans_guard before insert or update or delete on public.installment_plans
  for each row execute function private.guard_operation();
drop trigger entries_guard on public.entries;
create trigger entries_guard before insert or update or delete on public.entries
  for each row execute function private.guard_operation();
drop trigger transfers_guard on public.transfers;
create trigger transfers_guard before insert or update or delete on public.transfers
  for each row execute function private.guard_operation();
drop trigger adjustments_guard on public.adjustments;
create trigger adjustments_guard before insert or update or delete on public.adjustments
  for each row execute function private.guard_operation();
drop function private.is_locked(uuid, date);
drop function private.in_lead_in(uuid, date);

-- As before, and a purchase on a statement is in the statement's cycle.
create or replace function private.check_entry()
returns trigger
language plpgsql
set search_path = ''
as $$
declare
  v_section public.sections;
begin
  select * into v_section from public.sections where id = new.section_id;
  if v_section.direction <> 'both' and v_section.direction::text <> new.flow::text then
    raise exception 'section "%" does not accept % entries', v_section.name, new.flow;
  end if;
  if new.statement_id is not null and (
    v_section.settlement <> 'on_statement_payment'
    or not exists (
      select 1 from public.statements
      where id = new.statement_id and card_account_id = v_section.means_account_id
    )
  ) then
    raise exception 'statement % does not belong to the card of section "%"', new.statement_id, v_section.name;
  end if;
  if new.statement_id is not null and not exists (
    select 1 from public.statements where id = new.statement_id and cycle_id = new.cycle_id
  ) then
    raise exception 'a purchase on statement % is in the statement''s cycle', new.statement_id;
  end if;
  if new.installment_plan_id is not null and (
    not v_section.installments_allowed
    or not exists (
      select 1 from public.installment_plans
      where id = new.installment_plan_id and section_id = new.section_id
    )
  ) then
    raise exception 'section "%" does not take this installment plan', v_section.name;
  end if;
  return new;
end;
$$;

-- As before, and a statement stays in its cycle (its purchases are there).
create or replace function private.check_statement()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  if not exists (select 1 from public.money_accounts where id = new.card_account_id and kind = 'card') then
    raise exception 'statements belong to card accounts';
  end if;
  if tg_op = 'UPDATE' and new.cycle_id <> old.cycle_id then
    raise exception 'a statement stays in its cycle';
  end if;
  return new;
end;
$$;

-- Balance of a money account at the end of cycle `p_through` of its year: opening balance plus
-- the settled entries (a card's settle into the account it is paid from), transfers and
-- adjustments of that cycle and the ones before. The same rule as
-- `oeconomicae_analytics::balance`.
drop function private.account_balance(uuid, date);
create function private.account_balance(p_account uuid, p_through uuid)
returns numeric
language sql
stable
set search_path = ''
as $$
  with upto as (
    select c.id from public.cycles c
    join public.cycles t on t.id = p_through and t.fiscal_year_id = c.fiscal_year_id
    where c.start_date <= t.start_date
  )
  select a.opening_balance
    + coalesce((
        select sum(case e.flow when 'in' then e.settled_amount else -e.settled_amount end)
        from public.entries e
        join public.sections s on s.id = e.section_id
        join public.money_accounts m on m.id = s.means_account_id
        where coalesce(m.paid_from_account_id, m.id) = a.id and e.settled_at is not null
          and e.cycle_id in (select id from upto)
      ), 0)
    + coalesce((
        select sum(case when t.to_account_id = a.id then t.amount else -t.amount end)
        from public.transfers t
        where (t.to_account_id = a.id or t.from_account_id = a.id)
          and t.cycle_id in (select id from upto)
      ), 0)
    + coalesce((
        select sum(j.amount) from public.adjustments j
        where j.account_id = a.id and j.cycle_id in (select id from upto)
      ), 0)
  from public.money_accounts a
  where a.id = p_account
$$;
revoke all on function private.account_balance(uuid, uuid) from public, anon, authenticated;

-- As before; the balance is the cycle's, and the adjustment goes in the cycle.
create or replace function public.close_cycle(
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

  v_difference := p_bank_balance - private.account_balance(p_account, p_cycle);
  if v_difference <> 0 then
    if p_reason is null or btrim(p_reason) = '' then
      raise exception 'the bank balance differs from the computed balance by %', v_difference
        using hint = 'Give a reason to record the difference as an adjustment.';
    end if;
    insert into public.adjustments
      (household_id, fiscal_year_id, cycle_id, account_id, date, amount, reason)
    values (v_cycle.household_id, v_cycle.fiscal_year_id, p_cycle, p_account, v_cycle.end_date,
      v_difference, p_reason);
  end if;

  update public.cycles
  set closed_at = now(), bank_account_id = p_account, bank_balance = p_bank_balance
  where id = p_cycle;
  return v_difference;
end;
$$;

-- Creates statement `p_id` of card `p_card`, paid in cycle `p_cycle`, and attaches the
-- purchases `p_entries` (unattached ones of that cycle; the entries trigger checks each belongs
-- to that card).
drop function public.create_statement(uuid, uuid, uuid, date, date, uuid[]);
create function public.create_statement(
  p_id uuid,
  p_year uuid,
  p_cycle uuid,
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
  insert into public.statements
    (id, household_id, fiscal_year_id, cycle_id, card_account_id, closing_date, due_date)
  values (p_id, v_household, p_year, p_cycle, p_card, p_closing, p_due);
  update public.entries set statement_id = p_id
  where id = any(coalesce(p_entries, '{}')) and fiscal_year_id = p_year and cycle_id = p_cycle
    and statement_id is null;
end;
$$;
revoke all on function public.create_statement(uuid, uuid, uuid, uuid, date, date, uuid[]) from public, anon;
grant execute on function public.create_statement(uuid, uuid, uuid, uuid, date, date, uuid[]) to authenticated;

-- As before; each parcel is in its own cycle.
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
    (id, household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned,
     statement_id, installment_plan_id, installment_number, installment_count, checked)
  select id, household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned,
    statement_id, installment_plan_id, installment_number, installment_count, coalesce(checked, false)
  from jsonb_populate_recordset(null::public.entries, p_parcels);
end;
$$;

-- As in 0006: the previous year's closing balances are its last cycle's, and the carried
-- parcels come with their cycles.
create or replace function public.start_fiscal_year(p_year uuid, p_plans jsonb default '[]', p_parcels jsonb default '[]')
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_year public.fiscal_years;
  v_previous_label integer;
  v_previous_end date;
  v_previous_last uuid;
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
    select end_date, id into v_previous_end, v_previous_last from public.cycles
    where fiscal_year_id = v_year.copied_from order by start_date desc limit 1;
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
        and private.account_balance(p.id, v_previous_last) <> 0
        and not exists (
          select 1 from public.money_accounts c where c.fiscal_year_id = p_year and c.copied_from = p.id
        )
    ) then
      raise exception 'an account of fiscal year % ends with a balance but is not in fiscal year %',
        v_previous_label, v_year.label;
    end if;
    update public.money_accounts c
    set opening_balance = private.account_balance(c.copied_from, v_previous_last)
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
    (id, household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned,
     installment_plan_id, installment_number, installment_count)
  select id, v_year.household_id, p_year, cycle_id, section_id, date, description, flow, planned,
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

-- As in 0010, except that the year may end earlier: no record falls outside its cycles.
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
  select min(start_date) into v_start from public.cycles where fiscal_year_id = p_year;
  if (select min((n ->> 'start_date')::date) from jsonb_array_elements(p_cycles) n) <> v_start then
    raise exception 'a reopened fiscal year starts on the same day';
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

-- As in 0010, without the check on records' dates: they keep their cycles. A later year of the
-- household still starts the day after this one ends.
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
  select min(c.start_date) into v_next
  from public.cycles c join public.fiscal_years y on y.id = c.fiscal_year_id
  where y.household_id = v_year.household_id and y.label > v_year.label;
  if v_next is not null and v_next <> v_end + 1 then
    raise exception 'fiscal year % must end the day before the next one starts (%)', v_year.label, v_next;
  end if;
  update public.fiscal_years set state = 'operating' where id = p_year;
end;
$$;
