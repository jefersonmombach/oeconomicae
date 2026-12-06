-- The year boundary: records dated before the year, and starting the next year with the
-- balances and installment parcels the previous one hands over. Synthetic data only.
begin;
create extension if not exists pgtap with schema extensions;
select plan(24);

insert into auth.users (id, email, aud, role)
values ('dddddddd-0000-4000-8000-000000000001', 'dora@example.test', 'authenticated', 'authenticated');
insert into public.households (id, name) values ('d0000000-0000-4000-8000-000000000001', 'Casa D');
insert into public.household_members (household_id, user_id, role)
values ('d0000000-0000-4000-8000-000000000001', 'dddddddd-0000-4000-8000-000000000001', 'owner');

set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub":"dddddddd-0000-4000-8000-000000000001","role":"authenticated"}', true);

select public.create_fiscal_year('d0000000-0000-4000-8000-000000000001',
  '1d000000-0000-4000-8000-000000002027', 2027,
  '[{"id": "2d000000-0000-4000-8000-000000000001", "start_date": "2026-12-24", "end_date": "2027-01-23"},
    {"id": "2d000000-0000-4000-8000-000000000002", "start_date": "2027-01-24", "end_date": "2027-02-23"},
    {"id": "2d000000-0000-4000-8000-000000000003", "start_date": "2027-02-24", "end_date": "2027-03-23"}]');
insert into public.money_accounts (id, household_id, fiscal_year_id, name, kind, opening_balance) values
  ('3d000000-0000-4000-8000-000000000001', 'd0000000-0000-4000-8000-000000000001', '1d000000-0000-4000-8000-000000002027', 'Conta', 'checking', 1000.00),
  ('3d000000-0000-4000-8000-000000000003', 'd0000000-0000-4000-8000-000000000001', '1d000000-0000-4000-8000-000000002027', 'Extra', 'checking', 50.00);
insert into public.money_accounts (id, household_id, fiscal_year_id, name, kind, closing_day, due_day, paid_from_account_id) values
  ('3d000000-0000-4000-8000-000000000002', 'd0000000-0000-4000-8000-000000000001', '1d000000-0000-4000-8000-000000002027', 'Cartão', 'card', 20, 28, '3d000000-0000-4000-8000-000000000001');
insert into public.sections (id, household_id, fiscal_year_id, name, position, display, direction, means_account_id, settlement, budget, installments_allowed) values
  ('4d000000-0000-4000-8000-000000000001', 'd0000000-0000-4000-8000-000000000001', '1d000000-0000-4000-8000-000000002027', 'Principal', 0, 'principal_rows', 'both', '3d000000-0000-4000-8000-000000000001', 'on_execute', null, false),
  ('4d000000-0000-4000-8000-000000000002', 'd0000000-0000-4000-8000-000000000001', '1d000000-0000-4000-8000-000000002027', 'Crédito', 1, 'subsheet', 'out', '3d000000-0000-4000-8000-000000000002', 'on_statement_payment', 900.00, true);
select public.start_fiscal_year('1d000000-0000-4000-8000-000000002027');

-- Dates only inform (2026-12-06) ---------------------------------------------------------------

select lives_ok($$ insert into public.entries (id, household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned)
  values ('5d000000-0000-4000-8000-000000000001', 'd0000000-0000-4000-8000-000000000001', '1d000000-0000-4000-8000-000000002027',
    '2d000000-0000-4000-8000-000000000003', '4d000000-0000-4000-8000-000000000002', '2026-11-10', 'Presente', 'out', 80.00) $$,
  'a card purchase from before the year is recorded in the cycle that pays it');
select lives_ok($$ insert into public.entries (household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned)
  values ('d0000000-0000-4000-8000-000000000001', '1d000000-0000-4000-8000-000000002027',
    '2d000000-0000-4000-8000-000000000001', '4d000000-0000-4000-8000-000000000001', '2026-10-20', 'Luz', 'out', 10.00) $$,
  'and so is any other entry');
select throws_ok($$ insert into public.entries (household_id, fiscal_year_id, section_id, date, description, flow, planned)
  values ('d0000000-0000-4000-8000-000000000001', '1d000000-0000-4000-8000-000000002027',
    '4d000000-0000-4000-8000-000000000001', '2027-01-10', 'Sem ciclo', 'out', 10.00) $$,
  '23502', null, 'every record names its cycle');

-- An installment purchase late in the year --------------------------------------------------

select throws_ok($$ insert into public.installment_plans
  (household_id, fiscal_year_id, section_id, purchase_date, description, total, installment_count, continues)
  values ('d0000000-0000-4000-8000-000000000001', '1d000000-0000-4000-8000-000000002027',
    '4d000000-0000-4000-8000-000000000002', '2027-02-10', 'Falso', 100.00, 2, null) $$,
  '42501', null, 'only the start of a year writes which purchase a carried one continues');
-- Its first parcel is in the last cycle, the other four in the years after.
select lives_ok($$ select public.create_installment_plan(
  '{"id": "7d000000-0000-4000-8000-000000000001", "household_id": "d0000000-0000-4000-8000-000000000001",
    "fiscal_year_id": "1d000000-0000-4000-8000-000000002027", "section_id": "4d000000-0000-4000-8000-000000000002",
    "purchase_date": "2027-02-10", "description": "Sofá", "total": "500.00", "installment_count": 5}',
  '[{"id": "8d000000-0000-4000-8000-000000000001", "household_id": "d0000000-0000-4000-8000-000000000001",
     "fiscal_year_id": "1d000000-0000-4000-8000-000000002027", "section_id": "4d000000-0000-4000-8000-000000000002",
     "cycle_id": "2d000000-0000-4000-8000-000000000003", "date": "2027-02-10", "description": "Sofá", "flow": "out", "planned": "100.00",
     "installment_plan_id": "7d000000-0000-4000-8000-000000000001", "installment_number": 1, "installment_count": 5}]') $$,
  'an installment purchase keeps only the parcels paid in its year');

select lives_ok($$ select public.create_statement('6d000000-0000-4000-8000-000000000001',
  '1d000000-0000-4000-8000-000000002027', '2d000000-0000-4000-8000-000000000003', '3d000000-0000-4000-8000-000000000002', '2027-02-20', '2027-02-28',
  array['5d000000-0000-4000-8000-000000000001', '8d000000-0000-4000-8000-000000000001']::uuid[]) $$,
  'the purchase from before the year and the first parcel go on a statement');
select is(public.pay_statement('6d000000-0000-4000-8000-000000000001', '2027-02-28'), 180.00,
  'which is paid in the year');

-- The next year ---------------------------------------------------------------------------------

select lives_ok($$ select public.copy_fiscal_year('1d000000-0000-4000-8000-000000002027',
  '1d000000-0000-4000-8000-000000002028', 2028,
  '[{"id": "2d000000-0000-4000-8000-000000000101", "start_date": "2027-03-24", "end_date": "2027-04-23"},
    {"id": "2d000000-0000-4000-8000-000000000102", "start_date": "2027-04-24", "end_date": "2027-05-23"}]') $$,
  'the year is copied');
select is((select count(*) from public.money_accounts
  where fiscal_year_id = '1d000000-0000-4000-8000-000000002028' and copied_from is not null), 3::bigint,
  'each copied account knows where it came from');
select throws_like($$ update public.money_accounts set copied_from = id
  where fiscal_year_id = '1d000000-0000-4000-8000-000000002028' and name = 'Conta' $$,
  '%copied only from%', 'and only a row of the previous year can be its origin');

select throws_like($$ select public.start_fiscal_year('1d000000-0000-4000-8000-000000002028') $$,
  '%every cycle of fiscal year 2027 must be closed first%', 'it waits for the previous year to close');
select is(public.close_cycle('2d000000-0000-4000-8000-000000000001', '3d000000-0000-4000-8000-000000000001', 1000.00),
  0.00, 'the first cycle closes');
select is(public.close_cycle('2d000000-0000-4000-8000-000000000002', '3d000000-0000-4000-8000-000000000001', 1000.00),
  0.00, 'the second');
select is(public.close_cycle('2d000000-0000-4000-8000-000000000003', '3d000000-0000-4000-8000-000000000001', 820.00),
  0.00, 'and the last, after the statement was paid');

delete from public.money_accounts where fiscal_year_id = '1d000000-0000-4000-8000-000000002028' and name = 'Extra';
select throws_like($$ select public.start_fiscal_year('1d000000-0000-4000-8000-000000002028') $$,
  '%ends with a balance but is not in fiscal year 2028%', 'an account with money cannot be dropped');
select lives_ok($$ insert into public.money_accounts (household_id, fiscal_year_id, name, kind, opening_balance, copied_from)
  values ('d0000000-0000-4000-8000-000000000001', '1d000000-0000-4000-8000-000000002028', 'Extra', 'checking', 0,
    '3d000000-0000-4000-8000-000000000003') $$,
  'it is added back, copied from its origin');

reset role;
-- Written past the closed cycle's lock, as if left behind.
alter table public.entries disable trigger entries_guard;
insert into public.entries (id, household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned)
values ('5d000000-0000-4000-8000-000000000002', 'd0000000-0000-4000-8000-000000000001', '1d000000-0000-4000-8000-000000002027',
  '2d000000-0000-4000-8000-000000000003', '4d000000-0000-4000-8000-000000000002', '2027-03-01', 'Esquecida', 'out', 30.00);
alter table public.entries enable trigger entries_guard;
set local role authenticated;
select throws_like($$ select public.start_fiscal_year('1d000000-0000-4000-8000-000000002028') $$,
  '%2027 has card purchases not paid yet%', 'an unpaid card purchase of the previous year holds it back');
reset role;
alter table public.entries disable trigger entries_guard;
delete from public.entries where id = '5d000000-0000-4000-8000-000000000002';
alter table public.entries enable trigger entries_guard;
set local role authenticated;

select throws_like($$ select public.start_fiscal_year('1d000000-0000-4000-8000-000000002028') $$,
  '%parcels left that are not carried%', 'so do parcels left behind');
select throws_like(format($$ select public.start_fiscal_year('1d000000-0000-4000-8000-000000002028',
  '[{"id": "7d000000-0000-4000-8000-000000000002", "section_id": "%1$s", "purchase_date": "2027-02-10",
     "description": "Sofá", "total": "499.00", "installment_count": 5,
     "continues": "7d000000-0000-4000-8000-000000000001"}]',
  '[{"id": "8d000000-0000-4000-8000-000000000002", "section_id": "%1$s",
     "cycle_id": "2d000000-0000-4000-8000-000000000101", "date": "2027-02-10",
     "description": "Sofá", "flow": "out", "planned": "100.00",
     "installment_plan_id": "7d000000-0000-4000-8000-000000000002", "installment_number": 2, "installment_count": 5}]') $$,
  (select id from public.sections where fiscal_year_id = '1d000000-0000-4000-8000-000000002028' and name = 'Crédito')),
  '%continues one of the year%', 'a carried purchase must be the same purchase');
select lives_ok(format($$ select public.start_fiscal_year('1d000000-0000-4000-8000-000000002028',
  '[{"id": "7d000000-0000-4000-8000-000000000002", "section_id": "%1$s", "purchase_date": "2027-02-10",
     "description": "Sofá", "total": "500.00", "installment_count": 5,
     "continues": "7d000000-0000-4000-8000-000000000001"}]',
  '[{"id": "8d000000-0000-4000-8000-000000000002", "section_id": "%1$s",
     "cycle_id": "2d000000-0000-4000-8000-000000000101", "date": "2027-02-10",
     "description": "Sofá", "flow": "out", "planned": "100.00",
     "installment_plan_id": "7d000000-0000-4000-8000-000000000002", "installment_number": 2, "installment_count": 5},
    {"id": "8d000000-0000-4000-8000-000000000003", "section_id": "%1$s",
     "cycle_id": "2d000000-0000-4000-8000-000000000102", "date": "2027-02-10",
     "description": "Sofá", "flow": "out", "planned": "100.00",
     "installment_plan_id": "7d000000-0000-4000-8000-000000000002", "installment_number": 3, "installment_count": 5}]') $$,
  (select id from public.sections where fiscal_year_id = '1d000000-0000-4000-8000-000000002028' and name = 'Crédito')),
  'it starts with the parcels of its cycles, dated on the purchase');

select is((select opening_balance from public.money_accounts
  where fiscal_year_id = '1d000000-0000-4000-8000-000000002028' and name = 'Conta'), 820.00,
  'the checking account opens with its closing balance');
select is((select opening_balance from public.money_accounts
  where fiscal_year_id = '1d000000-0000-4000-8000-000000002028' and name = 'Extra'), 50.00,
  'and so does the account added back');
select is((select count(*) from public.entries where installment_plan_id = '7d000000-0000-4000-8000-000000000002'),
  2::bigint, 'the carried parcels are there');
select lives_ok($$ insert into public.entries (household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned)
  select 'd0000000-0000-4000-8000-000000000001', '1d000000-0000-4000-8000-000000002028',
    '2d000000-0000-4000-8000-000000000101', id, '2027-03-10', 'Livro', 'out', 40.00
  from public.sections where fiscal_year_id = '1d000000-0000-4000-8000-000000002028' and name = 'Crédito' $$,
  'and a card purchase from the last cycle of 2027 is recorded in 2028');

select * from finish();
rollback;
