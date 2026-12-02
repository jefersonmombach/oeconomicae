-- A household's fiscal years: configuration (cycles, money accounts, sections, recurring
-- templates) and operational records (budgets, statements, installment plans, entries,
-- transfers, adjustments). Spec: docs/sheets/gemini.md §2; layout: docs/supabase.md › Schema.
--
-- Every row carries `household_id` and `fiscal_year_id`. Foreign keys include
-- `fiscal_year_id`, and `(fiscal_year_id, household_id)` references `fiscal_years`, so a row can
-- only point at rows of its own fiscal year and household; RLS then limits rows to the user's
-- households.

create type public.year_state as enum ('configuring', 'operating', 'closed');
create type public.account_kind as enum ('checking', 'card');
create type public.section_display as enum ('principal_rows', 'subsheet');
create type public.direction as enum ('in', 'out', 'both');
create type public.settlement as enum ('on_execute', 'immediate', 'on_statement_payment');
create type public.flow as enum ('in', 'out');

create table public.fiscal_years (
  id uuid primary key default gen_random_uuid(),
  household_id uuid not null references public.households (id) on delete cascade,
  label integer not null check (label between 2000 and 9999),
  state public.year_state not null default 'configuring',
  -- The year whose configuration this one was copied from; its first cycle must start the day
  -- after that year's last cycle.
  copied_from uuid,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  unique (household_id, label),
  unique (id, household_id),
  foreign key (copied_from, household_id) references public.fiscal_years (id, household_id)
    on delete set null (copied_from)
);
create index fiscal_years_copied_from_idx on public.fiscal_years (copied_from);

create table public.cycles (
  id uuid primary key default gen_random_uuid(),
  household_id uuid not null,
  fiscal_year_id uuid not null,
  start_date date not null,
  end_date date not null,
  -- Set together by `close_cycle`.
  closed_at timestamptz,
  bank_account_id uuid,
  bank_balance numeric(14, 2),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  unique (id, fiscal_year_id),
  foreign key (fiscal_year_id, household_id) references public.fiscal_years (id, household_id)
    on delete cascade,
  check (end_date >= start_date),
  check ((closed_at is null) = (bank_balance is null) and (bank_balance is null) = (bank_account_id is null)),
  -- Cycles never overlap, within a year or across the household's years.
  exclude using gist (household_id with =, daterange(start_date, end_date, '[]') with &&)
);
create index cycles_fiscal_year_id_start_date_idx on public.cycles (fiscal_year_id, start_date);

create table public.money_accounts (
  id uuid primary key default gen_random_uuid(),
  household_id uuid not null,
  fiscal_year_id uuid not null,
  name text not null check (char_length(btrim(name)) between 1 and 200),
  kind public.account_kind not null,
  closing_day smallint check (closing_day between 1 and 31),
  due_day smallint check (due_day between 1 and 31),
  -- The checking account a card's statements are paid from.
  paid_from_account_id uuid,
  opening_balance numeric(14, 2) not null default 0,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  unique (id, fiscal_year_id),
  unique (fiscal_year_id, name),
  foreign key (fiscal_year_id, household_id) references public.fiscal_years (id, household_id)
    on delete cascade,
  foreign key (paid_from_account_id, fiscal_year_id) references public.money_accounts (id, fiscal_year_id),
  check (
    case kind
      when 'card' then closing_day is not null and due_day is not null and paid_from_account_id is not null
      else closing_day is null and due_day is null and paid_from_account_id is null
    end
  )
);
create index money_accounts_paid_from_account_id_idx on public.money_accounts (paid_from_account_id);

alter table public.cycles
  add foreign key (bank_account_id, fiscal_year_id) references public.money_accounts (id, fiscal_year_id);
create index cycles_bank_account_id_idx on public.cycles (bank_account_id);

create table public.sections (
  id uuid primary key default gen_random_uuid(),
  household_id uuid not null,
  fiscal_year_id uuid not null,
  name text not null check (char_length(btrim(name)) between 1 and 200),
  position smallint not null default 0 check (position >= 0),
  display public.section_display not null,
  direction public.direction not null,
  -- The money account the section's entries move.
  means_account_id uuid not null,
  settlement public.settlement not null,
  -- Default budget per cycle; null when the section has no balance control.
  budget numeric(14, 2) check (budget >= 0),
  installments_allowed boolean not null default false,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  unique (id, fiscal_year_id),
  unique (fiscal_year_id, name),
  foreign key (fiscal_year_id, household_id) references public.fiscal_years (id, household_id)
    on delete cascade,
  foreign key (means_account_id, fiscal_year_id) references public.money_accounts (id, fiscal_year_id)
);
create index sections_means_account_id_idx on public.sections (means_account_id);

create table public.recurring_templates (
  id uuid primary key default gen_random_uuid(),
  household_id uuid not null,
  fiscal_year_id uuid not null,
  section_id uuid not null,
  description text not null check (char_length(btrim(description)) between 1 and 200),
  flow public.flow not null,
  estimated numeric(14, 2) not null check (estimated >= 0),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  foreign key (fiscal_year_id, household_id) references public.fiscal_years (id, household_id)
    on delete cascade,
  foreign key (section_id, fiscal_year_id) references public.sections (id, fiscal_year_id)
    on delete cascade
);
create index recurring_templates_fiscal_year_id_idx on public.recurring_templates (fiscal_year_id);
create index recurring_templates_section_id_idx on public.recurring_templates (section_id);

-- A section's budget in one cycle, overriding the section's default.
create table public.budgets (
  id uuid primary key default gen_random_uuid(),
  household_id uuid not null,
  fiscal_year_id uuid not null,
  cycle_id uuid not null,
  section_id uuid not null,
  amount numeric(14, 2) not null check (amount >= 0),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  unique (cycle_id, section_id),
  foreign key (fiscal_year_id, household_id) references public.fiscal_years (id, household_id)
    on delete cascade,
  foreign key (cycle_id, fiscal_year_id) references public.cycles (id, fiscal_year_id),
  foreign key (section_id, fiscal_year_id) references public.sections (id, fiscal_year_id)
);
create index budgets_fiscal_year_id_idx on public.budgets (fiscal_year_id);
create index budgets_section_id_idx on public.budgets (section_id);

create table public.statements (
  id uuid primary key default gen_random_uuid(),
  household_id uuid not null,
  fiscal_year_id uuid not null,
  card_account_id uuid not null,
  closing_date date not null,
  due_date date not null,
  -- Set together by `pay_statement`.
  paid_amount numeric(14, 2) check (paid_amount >= 0),
  paid_at date,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  unique (id, fiscal_year_id),
  foreign key (fiscal_year_id, household_id) references public.fiscal_years (id, household_id)
    on delete cascade,
  foreign key (card_account_id, fiscal_year_id) references public.money_accounts (id, fiscal_year_id),
  check (due_date >= closing_date),
  check ((paid_amount is null) = (paid_at is null))
);
create index statements_fiscal_year_id_idx on public.statements (fiscal_year_id);
create index statements_card_account_id_idx on public.statements (card_account_id);

create table public.installment_plans (
  id uuid primary key default gen_random_uuid(),
  household_id uuid not null,
  fiscal_year_id uuid not null,
  section_id uuid not null,
  purchase_date date not null,
  description text not null check (char_length(btrim(description)) between 1 and 200),
  total numeric(14, 2) not null check (total > 0),
  installment_count smallint not null check (installment_count between 2 and 120),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  unique (id, installment_count, fiscal_year_id),
  foreign key (fiscal_year_id, household_id) references public.fiscal_years (id, household_id)
    on delete cascade,
  foreign key (section_id, fiscal_year_id) references public.sections (id, fiscal_year_id)
);
create index installment_plans_fiscal_year_id_idx on public.installment_plans (fiscal_year_id);
create index installment_plans_section_id_idx on public.installment_plans (section_id);

-- One line of a section. Planned until settled; settled entries count in the balance.
create table public.entries (
  id uuid primary key default gen_random_uuid(),
  household_id uuid not null,
  fiscal_year_id uuid not null,
  section_id uuid not null,
  -- Places the entry in a cycle (purchase date for card entries).
  date date not null,
  description text not null check (char_length(btrim(description)) between 1 and 200),
  flow public.flow not null,
  planned numeric(14, 2) not null check (planned >= 0),
  settled_amount numeric(14, 2) check (settled_amount >= 0),
  settled_at date,
  statement_id uuid,
  installment_plan_id uuid,
  installment_number smallint,
  installment_count smallint,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  foreign key (fiscal_year_id, household_id) references public.fiscal_years (id, household_id)
    on delete cascade,
  foreign key (section_id, fiscal_year_id) references public.sections (id, fiscal_year_id),
  foreign key (statement_id, fiscal_year_id) references public.statements (id, fiscal_year_id),
  foreign key (installment_plan_id, installment_count, fiscal_year_id)
    references public.installment_plans (id, installment_count, fiscal_year_id) on delete cascade,
  unique (installment_plan_id, installment_number),
  check ((settled_amount is null) = (settled_at is null)),
  check (
    (installment_plan_id is null) = (installment_number is null)
    and (installment_number is null) = (installment_count is null)
  ),
  check (installment_number between 1 and installment_count)
);
create index entries_fiscal_year_id_date_idx on public.entries (fiscal_year_id, date);
create index entries_section_id_idx on public.entries (section_id);
create index entries_statement_id_idx on public.entries (statement_id);

-- Money moved between two of the household's accounts: one record, never two entries.
create table public.transfers (
  id uuid primary key default gen_random_uuid(),
  household_id uuid not null,
  fiscal_year_id uuid not null,
  date date not null,
  from_account_id uuid not null,
  to_account_id uuid not null,
  amount numeric(14, 2) not null check (amount > 0),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  foreign key (fiscal_year_id, household_id) references public.fiscal_years (id, household_id)
    on delete cascade,
  foreign key (from_account_id, fiscal_year_id) references public.money_accounts (id, fiscal_year_id),
  foreign key (to_account_id, fiscal_year_id) references public.money_accounts (id, fiscal_year_id),
  check (from_account_id <> to_account_id)
);
create index transfers_fiscal_year_id_date_idx on public.transfers (fiscal_year_id, date);
create index transfers_from_account_id_idx on public.transfers (from_account_id);
create index transfers_to_account_id_idx on public.transfers (to_account_id);

-- An explicit balance correction, recorded by `close_cycle`.
create table public.adjustments (
  id uuid primary key default gen_random_uuid(),
  household_id uuid not null,
  fiscal_year_id uuid not null,
  account_id uuid not null,
  date date not null,
  amount numeric(14, 2) not null check (amount <> 0),
  reason text not null check (char_length(btrim(reason)) between 1 and 500),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  foreign key (fiscal_year_id, household_id) references public.fiscal_years (id, household_id)
    on delete cascade,
  foreign key (account_id, fiscal_year_id) references public.money_accounts (id, fiscal_year_id)
);
create index adjustments_fiscal_year_id_date_idx on public.adjustments (fiscal_year_id, date);
create index adjustments_account_id_idx on public.adjustments (account_id);

-- Invariants ---------------------------------------------------------------------------------

-- True when `p_date` falls in a closed cycle of the household.
create function private.is_locked(p_household uuid, p_date date)
returns boolean
language sql
stable
set search_path = ''
as $$
  select exists (
    select 1 from public.cycles
    where household_id = p_household
      and closed_at is not null
      and daterange(start_date, end_date, '[]') @> p_date
  )
$$;

-- Configuration (cycles, money accounts, sections, templates) changes only while its fiscal
-- year is configuring. The one exception is `close_cycle` setting a cycle's closing columns,
-- which users cannot write directly (column grants below).
create function private.guard_configuration()
returns trigger
language plpgsql
set search_path = ''
as $$
declare
  v_row jsonb := case when tg_op = 'DELETE' then to_jsonb(old) else to_jsonb(new) end;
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
  select state into v_state from public.fiscal_years where id = (v_row ->> 'fiscal_year_id')::uuid;
  -- No year: it is being deleted and this row goes with it.
  if found and v_state <> 'configuring' then
    raise exception 'the configuration of fiscal year % is frozen (%)', v_row ->> 'fiscal_year_id', v_state
      using hint = 'Configuration changes only while the year is configuring; adjust it in next year''s copy.';
  end if;
  if tg_op = 'DELETE' then
    return old;
  end if;
  return new;
end;
$$;

-- Operational records change only while their fiscal year is operating, and never in a closed
-- cycle. Trigger arguments name the record's date columns: the first places it in a cycle and
-- must fall inside its fiscal year; every one is checked against closed cycles, old and new
-- values. A `cycle_id` column is checked the same way. An update that only settles a record
-- (`settled_amount` and `settled_at` from null to set) is checked by its settlement date alone:
-- paying a card statement settles purchases dated in an earlier, possibly closed, cycle.
create function private.guard_operation()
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
    foreach v_column in array coalesce(tg_argv, '{}'::text[]) loop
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

-- An entry's flow must be allowed by its section; a statement only goes with a card section
-- whose card it belongs to; installments only where the section allows them.
create function private.check_entry()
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

create function private.check_statement()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  if not exists (select 1 from public.money_accounts where id = new.card_account_id and kind = 'card') then
    raise exception 'statements belong to card accounts';
  end if;
  return new;
end;
$$;

create trigger cycles_guard before insert or update or delete on public.cycles
  for each row execute function private.guard_configuration();
create trigger money_accounts_guard before insert or update or delete on public.money_accounts
  for each row execute function private.guard_configuration();
create trigger sections_guard before insert or update or delete on public.sections
  for each row execute function private.guard_configuration();
create trigger recurring_templates_guard before insert or update or delete on public.recurring_templates
  for each row execute function private.guard_configuration();

create trigger budgets_guard before insert or update or delete on public.budgets
  for each row execute function private.guard_operation();
create trigger statements_guard before insert or update or delete on public.statements
  for each row execute function private.guard_operation();
create trigger installment_plans_guard before insert or update or delete on public.installment_plans
  for each row execute function private.guard_operation('purchase_date');
create trigger entries_guard before insert or update or delete on public.entries
  for each row execute function private.guard_operation('date', 'settled_at');
create trigger transfers_guard before insert or update or delete on public.transfers
  for each row execute function private.guard_operation('date');
create trigger adjustments_guard before insert or update or delete on public.adjustments
  for each row execute function private.guard_operation('date');

create trigger entries_check before insert or update on public.entries
  for each row execute function private.check_entry();
create trigger statements_check before insert or update on public.statements
  for each row execute function private.check_statement();

-- Timestamps, audit, RLS and grants, the same for every table of a fiscal year.
do $$
declare
  v_table text;
begin
  foreach v_table in array array[
    'fiscal_years', 'cycles', 'money_accounts', 'sections', 'recurring_templates', 'budgets',
    'statements', 'installment_plans', 'entries', 'transfers', 'adjustments'
  ] loop
    execute format(
      'create trigger %1$s_touch before update on public.%1$I
         for each row execute function private.touch_updated_at()', v_table);
    execute format(
      'create trigger %1$s_audit after insert or update or delete on public.%1$I
         for each row execute function private.audit()', v_table);
    execute format('alter table public.%I enable row level security', v_table);
    execute format(
      'create policy %1$s_member on public.%1$I for all to authenticated
         using (household_id in (select private.user_household_ids()))
         with check (household_id in (select private.user_household_ids()))', v_table);
    execute format('create index %1$s_household_id_idx on public.%1$I (household_id)', v_table);
    execute format('revoke all on public.%I from anon, authenticated', v_table);
    execute format('grant select, insert, update, delete on public.%I to authenticated', v_table);
  end loop;
end;
$$;

-- A fiscal year's state moves only through `start_fiscal_year`, and a year can be deleted only
-- while configuring. A cycle is closed only by `close_cycle`.
revoke insert, update on public.fiscal_years from authenticated;
grant insert (id, household_id, label, copied_from) on public.fiscal_years to authenticated;
grant update (label) on public.fiscal_years to authenticated;
create policy fiscal_years_delete_configuring on public.fiscal_years
  as restrictive for delete to authenticated
  using (state = 'configuring');

revoke insert, update on public.cycles from authenticated;
grant insert (id, household_id, fiscal_year_id, start_date, end_date) on public.cycles to authenticated;
grant update (start_date, end_date) on public.cycles to authenticated;
