-- Card statements and installment purchases, as a household member. Synthetic data only.
begin;
create extension if not exists pgtap with schema extensions;
select plan(15);

insert into auth.users (id, email, aud, role)
values ('cccccccc-0000-4000-8000-000000000001', 'carla@example.test', 'authenticated', 'authenticated');
insert into public.households (id, name) values ('c0000000-0000-4000-8000-000000000001', 'Casa C');
insert into public.household_members (household_id, user_id, role)
values ('c0000000-0000-4000-8000-000000000001', 'cccccccc-0000-4000-8000-000000000001', 'owner');

set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub":"cccccccc-0000-4000-8000-000000000001","role":"authenticated"}', true);

select public.create_fiscal_year('c0000000-0000-4000-8000-000000000001',
  '1c000000-0000-4000-8000-000000002027', 2027,
  '[{"id": "2c000000-0000-4000-8000-000000000001", "start_date": "2026-12-24", "end_date": "2027-01-23"},
    {"id": "2c000000-0000-4000-8000-000000000002", "start_date": "2027-01-24", "end_date": "2027-02-23"},
    {"id": "2c000000-0000-4000-8000-000000000003", "start_date": "2027-02-24", "end_date": "2027-03-23"}]');
insert into public.money_accounts (id, household_id, fiscal_year_id, name, kind, opening_balance) values
  ('3c000000-0000-4000-8000-000000000001', 'c0000000-0000-4000-8000-000000000001', '1c000000-0000-4000-8000-000000002027', 'Conta', 'checking', 1000.00);
insert into public.money_accounts (id, household_id, fiscal_year_id, name, kind, closing_day, due_day, paid_from_account_id) values
  ('3c000000-0000-4000-8000-000000000002', 'c0000000-0000-4000-8000-000000000001', '1c000000-0000-4000-8000-000000002027', 'Cartão', 'card', 15, 25, '3c000000-0000-4000-8000-000000000001'),
  ('3c000000-0000-4000-8000-000000000003', 'c0000000-0000-4000-8000-000000000001', '1c000000-0000-4000-8000-000000002027', 'Outro cartão', 'card', 10, 20, '3c000000-0000-4000-8000-000000000001');
insert into public.sections (id, household_id, fiscal_year_id, name, position, display, direction, means_account_id, settlement, budget, installments_allowed) values
  ('4c000000-0000-4000-8000-000000000001', 'c0000000-0000-4000-8000-000000000001', '1c000000-0000-4000-8000-000000002027', 'Principal', 0, 'principal_rows', 'both', '3c000000-0000-4000-8000-000000000001', 'on_execute', null, false),
  ('4c000000-0000-4000-8000-000000000002', 'c0000000-0000-4000-8000-000000000001', '1c000000-0000-4000-8000-000000002027', 'Crédito', 1, 'subsheet', 'out', '3c000000-0000-4000-8000-000000000002', 'on_statement_payment', 900.00, true),
  ('4c000000-0000-4000-8000-000000000003', 'c0000000-0000-4000-8000-000000000001', '1c000000-0000-4000-8000-000000002027', 'Outro', 2, 'subsheet', 'out', '3c000000-0000-4000-8000-000000000003', 'on_statement_payment', null, false);
select public.start_fiscal_year('1c000000-0000-4000-8000-000000002027');

-- The card purchases were made in cycle 1's days and are recorded in cycle 2, which pays them.
insert into public.entries (id, household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned) values
  ('5c000000-0000-4000-8000-000000000001', 'c0000000-0000-4000-8000-000000000001', '1c000000-0000-4000-8000-000000002027', '2c000000-0000-4000-8000-000000000002', '4c000000-0000-4000-8000-000000000002', '2027-01-10', 'Mercado', 'out', 120.00),
  ('5c000000-0000-4000-8000-000000000002', 'c0000000-0000-4000-8000-000000000001', '1c000000-0000-4000-8000-000000002027', '2c000000-0000-4000-8000-000000000002', '4c000000-0000-4000-8000-000000000003', '2027-01-11', 'Livro', 'out', 45.00),
  ('5c000000-0000-4000-8000-000000000003', 'c0000000-0000-4000-8000-000000000001', '1c000000-0000-4000-8000-000000002027', '2c000000-0000-4000-8000-000000000001', '4c000000-0000-4000-8000-000000000001', '2027-01-12', 'Luz', 'out', 180.00),
  ('5c000000-0000-4000-8000-000000000004', 'c0000000-0000-4000-8000-000000000001', '1c000000-0000-4000-8000-000000002027', '2c000000-0000-4000-8000-000000000002', '4c000000-0000-4000-8000-000000000001', '2027-01-30', 'Gás', 'out', 90.00);

select is((select checked from public.entries where id = '5c000000-0000-4000-8000-000000000001'), false,
  'an item starts unchecked');

-- Statements ---------------------------------------------------------------------------------

select lives_ok($$ select public.create_statement('6c000000-0000-4000-8000-000000000001',
  '1c000000-0000-4000-8000-000000002027', '2c000000-0000-4000-8000-000000000002', '3c000000-0000-4000-8000-000000000002', '2027-01-15', '2027-01-25',
  array['5c000000-0000-4000-8000-000000000001']::uuid[]) $$,
  'a statement is created with the purchases it collects');
select is((select statement_id from public.entries where id = '5c000000-0000-4000-8000-000000000001'),
  '6c000000-0000-4000-8000-000000000001'::uuid, 'its card''s purchase is attached');
select is((select count(*) from public.statements), 1::bigint, 'one statement exists');
select throws_like($$ select public.create_statement('6c000000-0000-4000-8000-000000000002',
  '1c000000-0000-4000-8000-000000002027', '2c000000-0000-4000-8000-000000000002', '3c000000-0000-4000-8000-000000000003', '2027-01-10', '2027-01-20',
  array['5c000000-0000-4000-8000-000000000004']::uuid[]) $$,
  '%does not belong to the card%', 'a purchase of another section is never attached');

-- A closed cycle and the card ------------------------------------------------------------------

select public.close_cycle('2c000000-0000-4000-8000-000000000001', '3c000000-0000-4000-8000-000000000001', 1000.00);
select throws_like($$ update public.entries set planned = 170 where id = '5c000000-0000-4000-8000-000000000003' $$,
  '%is closed%', 'an item of a closed cycle is locked');
select lives_ok($$ update public.entries set checked = true, planned = 118.90
  where id = '5c000000-0000-4000-8000-000000000001' $$,
  'a card purchase dated in its days but in the open cycle is checked and corrected');
select throws_like($$ select public.create_statement('6c000000-0000-4000-8000-000000000009',
  '1c000000-0000-4000-8000-000000002027', '2c000000-0000-4000-8000-000000000001', '3c000000-0000-4000-8000-000000000002', '2026-12-15', '2026-12-25',
  '{}'::uuid[]) $$, '%is closed%', 'no statement opens in a closed cycle');
select lives_ok($$ select public.create_statement('6c000000-0000-4000-8000-000000000003',
  '1c000000-0000-4000-8000-000000002027', '2c000000-0000-4000-8000-000000000003', '3c000000-0000-4000-8000-000000000002', '2027-02-15', '2027-02-25',
  '{}'::uuid[]) $$, 'the next statement is created');
select throws_like($$ update public.entries set statement_id = '6c000000-0000-4000-8000-000000000003'
  where id = '5c000000-0000-4000-8000-000000000001' $$,
  '%in the statement''s cycle%', 'a purchase does not move to it without its cycle');
select lives_ok($$ update public.entries set statement_id = '6c000000-0000-4000-8000-000000000003',
  cycle_id = '2c000000-0000-4000-8000-000000000003' where id = '5c000000-0000-4000-8000-000000000001' $$,
  'with it, the purchase moves');
select is(public.pay_statement('6c000000-0000-4000-8000-000000000003', '2027-02-25'), 118.90,
  'paying it settles the purchase at its checked amount');

-- Installments -------------------------------------------------------------------------------

select throws_like($$ select public.create_installment_plan(
  '{"id": "7c000000-0000-4000-8000-000000000001", "household_id": "c0000000-0000-4000-8000-000000000001",
    "fiscal_year_id": "1c000000-0000-4000-8000-000000002027", "section_id": "4c000000-0000-4000-8000-000000000002",
    "purchase_date": "2027-01-25", "description": "Geladeira", "total": "300.01", "installment_count": 3}',
  '[{"id": "8c000000-0000-4000-8000-000000000001", "household_id": "c0000000-0000-4000-8000-000000000001",
     "fiscal_year_id": "1c000000-0000-4000-8000-000000002027", "section_id": "4c000000-0000-4000-8000-000000000002",
     "cycle_id": "2c000000-0000-4000-8000-000000000002", "date": "2027-01-25", "description": "Geladeira", "flow": "out", "planned": "100.03",
     "installment_plan_id": "7c000000-0000-4000-8000-000000000001", "installment_number": 1, "installment_count": 3},
    {"id": "8c000000-0000-4000-8000-000000000002", "household_id": "c0000000-0000-4000-8000-000000000001",
     "fiscal_year_id": "1c000000-0000-4000-8000-000000002027", "section_id": "4c000000-0000-4000-8000-000000000002",
     "cycle_id": "2c000000-0000-4000-8000-000000000003", "date": "2027-01-25", "description": "Geladeira", "flow": "out", "planned": "99.99",
     "installment_plan_id": "7c000000-0000-4000-8000-000000000001", "installment_number": 2, "installment_count": 3},
    {"id": "8c000000-0000-4000-8000-000000000003", "household_id": "c0000000-0000-4000-8000-000000000001",
     "fiscal_year_id": "1c000000-0000-4000-8000-000000002027", "section_id": "4c000000-0000-4000-8000-000000000002",
     "cycle_id": "2c000000-0000-4000-8000-000000000999", "date": "2027-01-25", "description": "Geladeira", "flow": "out", "planned": "99.99",
     "installment_plan_id": "7c000000-0000-4000-8000-000000000001", "installment_number": 3, "installment_count": 3}]') $$,
  '%violates foreign key constraint%', 'a parcel in a cycle the year does not have is refused');
select is((select count(*) from public.installment_plans), 0::bigint, 'and nothing of the purchase is left');
select lives_ok($$ select public.create_installment_plan(
  '{"id": "7c000000-0000-4000-8000-000000000001", "household_id": "c0000000-0000-4000-8000-000000000001",
    "fiscal_year_id": "1c000000-0000-4000-8000-000000002027", "section_id": "4c000000-0000-4000-8000-000000000002",
    "purchase_date": "2027-01-25", "description": "Geladeira", "total": "200.01", "installment_count": 2}',
  '[{"id": "8c000000-0000-4000-8000-000000000001", "household_id": "c0000000-0000-4000-8000-000000000001",
     "fiscal_year_id": "1c000000-0000-4000-8000-000000002027", "section_id": "4c000000-0000-4000-8000-000000000002",
     "cycle_id": "2c000000-0000-4000-8000-000000000002", "date": "2027-01-25", "description": "Geladeira", "flow": "out", "planned": "100.01",
     "installment_plan_id": "7c000000-0000-4000-8000-000000000001", "installment_number": 1, "installment_count": 2},
    {"id": "8c000000-0000-4000-8000-000000000002", "household_id": "c0000000-0000-4000-8000-000000000001",
     "fiscal_year_id": "1c000000-0000-4000-8000-000000002027", "section_id": "4c000000-0000-4000-8000-000000000002",
     "cycle_id": "2c000000-0000-4000-8000-000000000003", "date": "2027-01-25", "description": "Geladeira", "flow": "out", "planned": "100.00",
     "installment_plan_id": "7c000000-0000-4000-8000-000000000001", "installment_number": 2, "installment_count": 2}]') $$,
  'an installment purchase is created with its parcels');

select * from finish();
rollback;
