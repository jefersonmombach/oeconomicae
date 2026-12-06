-- A fiscal year from configuration to closing cycles and paying a statement, as a household
-- member. Synthetic data only.
begin;
create extension if not exists pgtap with schema extensions;
select plan(56);

insert into auth.users (id, email, aud, role)
values ('aaaaaaaa-0000-4000-8000-000000000001', 'alice@example.test', 'authenticated', 'authenticated');
insert into public.households (id, name) values ('a0000000-0000-4000-8000-000000000001', 'Casa A');
insert into public.household_members (household_id, user_id, role)
values ('a0000000-0000-4000-8000-000000000001', 'aaaaaaaa-0000-4000-8000-000000000001', 'owner');

set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub":"aaaaaaaa-0000-4000-8000-000000000001","role":"authenticated"}', true);

-- Configuration ------------------------------------------------------------------------------

insert into public.fiscal_years (id, household_id, label)
values ('10000000-0000-4000-8000-000000002027', 'a0000000-0000-4000-8000-000000000001', 2027);
insert into public.cycles (id, household_id, fiscal_year_id, start_date, end_date) values
  ('20000000-0000-4000-8000-000000000001', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '2026-12-24', '2027-01-23'),
  ('20000000-0000-4000-8000-000000000002', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '2027-01-24', '2027-02-23'),
  ('20000000-0000-4000-8000-000000000003', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '2027-02-24', '2027-03-23');
insert into public.money_accounts (id, household_id, fiscal_year_id, name, kind, opening_balance) values
  ('30000000-0000-4000-8000-000000000001', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', 'Conta Corrente', 'checking', 1500.00),
  ('30000000-0000-4000-8000-000000000003', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', 'Fundo de Reserva', 'checking', 10000.00);
insert into public.money_accounts (id, household_id, fiscal_year_id, name, kind, closing_day, due_day, paid_from_account_id)
values ('30000000-0000-4000-8000-000000000002', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', 'Cartão', 'card', 20, 28, '30000000-0000-4000-8000-000000000001');
insert into public.sections (id, household_id, fiscal_year_id, name, position, display, direction, means_account_id, settlement, budget, installments_allowed) values
  ('40000000-0000-4000-8000-000000000001', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', 'Principal', 0, 'principal_rows', 'both', '30000000-0000-4000-8000-000000000001', 'on_execute', null, false),
  ('40000000-0000-4000-8000-000000000002', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', 'Débito', 1, 'subsheet', 'out', '30000000-0000-4000-8000-000000000001', 'immediate', 800.00, false),
  ('40000000-0000-4000-8000-000000000003', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', 'Crédito', 2, 'subsheet', 'out', '30000000-0000-4000-8000-000000000002', 'on_statement_payment', 1200.00, true);
insert into public.recurring_templates (household_id, fiscal_year_id, section_id, description, flow, estimated)
values ('a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '40000000-0000-4000-8000-000000000001', 'Luz', 'out', 400.00);

-- Validation on start.
update public.cycles set start_date = '2027-02-25' where id = '20000000-0000-4000-8000-000000000003';
select throws_like($$ select public.start_fiscal_year('10000000-0000-4000-8000-000000002027') $$,
  '%leave a gap%', 'cycles with a gap do not start');
update public.cycles set start_date = '2027-02-24' where id = '20000000-0000-4000-8000-000000000003';

select throws_ok($$ insert into public.cycles (household_id, fiscal_year_id, start_date, end_date)
  values ('a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '2027-03-01', '2027-03-31') $$,
  '23P01', null, 'overlapping cycles are rejected');

update public.sections set settlement = 'on_statement_payment' where id = '40000000-0000-4000-8000-000000000002';
select throws_like($$ select public.start_fiscal_year('10000000-0000-4000-8000-000000002027') $$,
  '%exactly when its means is a card%', 'a card settlement needs a card');
update public.sections set settlement = 'immediate' where id = '40000000-0000-4000-8000-000000000002';

update public.recurring_templates set flow = 'in';
update public.sections set direction = 'out' where id = '40000000-0000-4000-8000-000000000001';
select throws_like($$ select public.start_fiscal_year('10000000-0000-4000-8000-000000002027') $$,
  '%flow is not allowed%', 'a template must fit its section''s direction');
update public.sections set direction = 'both' where id = '40000000-0000-4000-8000-000000000001';
update public.recurring_templates set flow = 'out';

select throws_like($$ insert into public.entries (household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned)
  values ('a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000001', '40000000-0000-4000-8000-000000000001', '2026-12-24', 'Cedo', 'in', 1) $$,
  '%only while it is operating%', 'no records while configuring');

select throws_ok($$ update public.fiscal_years set state = 'operating' $$,
  '42501', null, 'the state cannot be written directly');

select lives_ok($$ select public.start_fiscal_year('10000000-0000-4000-8000-000000002027') $$,
  'a complete configuration starts');
select is((select state from public.fiscal_years where id = '10000000-0000-4000-8000-000000002027'),
  'operating'::public.year_state, 'the year is operating');
select throws_like($$ select public.start_fiscal_year('10000000-0000-4000-8000-000000002027') $$,
  '%already operating%', 'a year starts once');

-- Frozen configuration.
select throws_like($$ update public.sections set budget = 900 where id = '40000000-0000-4000-8000-000000000002' $$,
  '%is frozen%', 'sections are frozen while operating');
select throws_like($$ delete from public.recurring_templates $$, '%is frozen%', 'templates are frozen');
select throws_like($$ update public.cycles set end_date = '2027-03-24' where id = '20000000-0000-4000-8000-000000000003' $$,
  '%is frozen%', 'cycles are frozen');
delete from public.fiscal_years where id = '10000000-0000-4000-8000-000000002027';
select is((select count(*) from public.fiscal_years), 1::bigint, 'an operating year cannot be deleted');

-- Records ----------------------------------------------------------------------------------

select throws_like($$ insert into public.entries (household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned)
  values ('a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000001', '40000000-0000-4000-8000-000000000002', '2026-12-26', 'Estorno', 'in', 10) $$,
  '%does not accept in entries%', 'a section''s direction limits the flow');
-- A record is in a cycle of its year; its date may be any day (decided on 2026-12-06).
select throws_ok($$ insert into public.entries (household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned)
  values ('a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000999', '40000000-0000-4000-8000-000000000002', '2027-01-01', 'Perdido', 'out', 10) $$,
  '23503', null, 'an entry is in a cycle of its year');
select lives_ok($$ insert into public.entries (household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned)
  values ('a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000003', '40000000-0000-4000-8000-000000000002', '2027-05-01', 'Tarde', 'out', 10) $$,
  'dated after the year, it still goes in the cycle it is recorded in');

insert into public.statements (id, household_id, fiscal_year_id, cycle_id, card_account_id, closing_date, due_date)
values ('60000000-0000-4000-8000-000000000001', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000002', '30000000-0000-4000-8000-000000000002', '2027-01-20', '2027-01-28');
select throws_like($$ insert into public.entries (household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned, statement_id)
  values ('a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000002', '40000000-0000-4000-8000-000000000002', '2026-12-26', 'Errado', 'out', 10, '60000000-0000-4000-8000-000000000001') $$,
  '%does not belong to the card%', 'statements only go with card sections');
select throws_like($$ insert into public.entries (household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned, statement_id)
  values ('a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000001', '40000000-0000-4000-8000-000000000003', '2026-12-26', 'Outro ciclo', 'out', 10, '60000000-0000-4000-8000-000000000001') $$,
  '%in the statement''s cycle%', 'a purchase on a statement is in its cycle');
select throws_ok($$ insert into public.statements (household_id, fiscal_year_id, cycle_id, card_account_id, closing_date, due_date)
  values ('a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000002', '30000000-0000-4000-8000-000000000002', '2027-01-21', '2027-01-29') $$,
  '23505', null, 'a card has one statement per cycle');

insert into public.entries (id, household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned, settled_amount, settled_at, statement_id) values
  ('70000000-0000-4000-8000-000000000001', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000001', '40000000-0000-4000-8000-000000000001', '2026-12-24', 'Salário', 'in', 5000.00, 5000.00, '2026-12-24', null),
  ('70000000-0000-4000-8000-000000000002', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000001', '40000000-0000-4000-8000-000000000001', '2027-01-05', 'Luz', 'out', 400.00, null, null, null),
  ('70000000-0000-4000-8000-000000000003', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000001', '40000000-0000-4000-8000-000000000002', '2026-12-27', 'Mercado', 'out', 234.50, 234.50, '2026-12-27', null),
  ('70000000-0000-4000-8000-000000000004', 'a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000002', '40000000-0000-4000-8000-000000000003', '2027-01-20', 'Farmácia', 'out', 250.00, null, null, '60000000-0000-4000-8000-000000000001');
insert into public.transfers (household_id, fiscal_year_id, cycle_id, date, from_account_id, to_account_id, amount)
values ('a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000001', '2026-12-26', '30000000-0000-4000-8000-000000000003', '30000000-0000-4000-8000-000000000001', 1000.00);
select throws_ok($$ insert into public.transfers (household_id, fiscal_year_id, cycle_id, date, from_account_id, to_account_id, amount)
  values ('a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000001', '2026-12-26', '30000000-0000-4000-8000-000000000001', '30000000-0000-4000-8000-000000000001', 1) $$,
  '23514', null, 'a transfer needs two accounts');

-- Closing a cycle ------------------------------------------------------------------------------

-- Computed checking balance of cycle 1: 1.500 + 5.000 − 234,50 + 1.000 = 7.265,50 (the card
-- purchase is in cycle 2 and the planned light bill never counts).
select throws_like($$ select public.close_cycle('20000000-0000-4000-8000-000000000002', '30000000-0000-4000-8000-000000000001', 0) $$,
  '%earlier cycles first%', 'cycles close in order');
select throws_like($$ select public.close_cycle('20000000-0000-4000-8000-000000000001', '30000000-0000-4000-8000-000000000001', 7253.00) $$,
  '%differs from the computed balance by -12.50%', 'a difference needs a reason');
select is(public.close_cycle('20000000-0000-4000-8000-000000000001', '30000000-0000-4000-8000-000000000001', 7253.00, 'Tarifa'),
  -12.50, 'the difference is returned');
select is((select (amount, cycle_id)::text from public.adjustments),
  (-12.50, '20000000-0000-4000-8000-000000000001'::uuid)::text, 'and recorded as an adjustment in the cycle');
select isnt((select closed_at from public.cycles where id = '20000000-0000-4000-8000-000000000001'), null,
  'the cycle is closed');

select throws_like($$ insert into public.entries (household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned)
  values ('a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000001', '40000000-0000-4000-8000-000000000002', '2027-02-10', 'Esquecido', 'out', 10) $$,
  '%is closed%', 'no new entries in a closed cycle');
select throws_like($$ update public.entries set planned = 1 where id = '70000000-0000-4000-8000-000000000001' $$,
  '%is closed%', 'no edits in a closed cycle');
select throws_like($$ update public.entries set cycle_id = '20000000-0000-4000-8000-000000000002' where id = '70000000-0000-4000-8000-000000000002' $$,
  '%is closed%', 'nor moving one out of it');
select throws_like($$ delete from public.entries where id = '70000000-0000-4000-8000-000000000003' $$,
  '%is closed%', 'no deletions in a closed cycle');
select lives_ok($$ insert into public.entries (household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned)
  values ('a0000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000002027', '20000000-0000-4000-8000-000000000002', '40000000-0000-4000-8000-000000000001', '2027-01-10', 'Esquecido', 'out', 10) $$,
  'one dated in the closed cycle''s days goes in an open one');
select throws_ok($$ update public.cycles set closed_at = null where id = '20000000-0000-4000-8000-000000000001' $$,
  '42501', null, 'a cycle cannot be reopened directly');

-- Paying a statement settles a purchase dated in the closed cycle's days, in its own open one.
select is(public.pay_statement('60000000-0000-4000-8000-000000000001', '2027-01-28'), 250.00,
  'the statement total is paid');
select is((select settled_at from public.entries where id = '70000000-0000-4000-8000-000000000004'),
  '2027-01-28'::date, 'its purchases settle on the payment date');
select throws_like($$ select public.pay_statement('60000000-0000-4000-8000-000000000001', '2027-01-29') $$,
  '%already paid%', 'a statement is paid once');

-- Audit ------------------------------------------------------------------------------------

select ok((select count(*) from public.audit_log
  where table_name = 'entries' and user_id = 'aaaaaaaa-0000-4000-8000-000000000001') >= 5,
  'every entry change is audited with its user');
select throws_ok($$ insert into public.audit_log (household_id, table_name, row_id, action)
  values ('a0000000-0000-4000-8000-000000000001', 'entries', gen_random_uuid(), 'delete') $$,
  '42501', null, 'users cannot write the audit log');

-- Next year ------------------------------------------------------------------------------

select lives_ok($$ select public.copy_fiscal_year('10000000-0000-4000-8000-000000002027',
  '10000000-0000-4000-8000-000000002028', 2028,
  '[{"id": "20000000-0000-4000-8000-000000000101", "start_date": "2027-03-25", "end_date": "2027-04-23"}]') $$,
  'the configuration is copied into the next year');
select is((select count(*) from public.money_accounts a join public.fiscal_years y on y.id = a.fiscal_year_id
  where y.label = 2028), 3::bigint, 'with its money accounts');
select ok(exists (
  select 1 from public.money_accounts c
  join public.money_accounts p on p.id = c.paid_from_account_id and p.fiscal_year_id = c.fiscal_year_id
  join public.fiscal_years y on y.id = c.fiscal_year_id
  where y.label = 2028 and p.name = 'Conta Corrente'), 'the card is paid from the copied checking account');
select is((select count(*) from public.recurring_templates t join public.sections s on s.id = t.section_id
  join public.fiscal_years y on y.id = s.fiscal_year_id where y.label = 2028), 1::bigint,
  'templates point at the copied sections');
select is((select count(*) from public.cycles where fiscal_year_id = '10000000-0000-4000-8000-000000002028'),
  1::bigint, 'and the year is born with its cycles');
select throws_like($$ select public.start_fiscal_year('10000000-0000-4000-8000-000000002028') $$,
  '%must start on 2027-03-24%', 'the next year starts the day after the previous one');
select lives_ok($$ select public.set_fiscal_year_cycles('10000000-0000-4000-8000-000000002028',
  '[{"id": "20000000-0000-4000-8000-000000000102", "start_date": "2027-03-24", "end_date": "2027-04-23"}]') $$,
  'its cycles are replaced while it is configuring');
select throws_like($$ select public.start_fiscal_year('10000000-0000-4000-8000-000000002028') $$,
  '%every cycle of fiscal year 2027 must be closed first%',
  'it starts only once the previous year is closed, since its opening balances come from there');
-- Nothing settles in cycles 2 and 3 after the statement, so the checking account stays at
-- 7.003,00.
select is(public.close_cycle('20000000-0000-4000-8000-000000000002', '30000000-0000-4000-8000-000000000001', 7003.00),
  0.00, 'the second cycle of 2027 closes');
select is(public.close_cycle('20000000-0000-4000-8000-000000000003', '30000000-0000-4000-8000-000000000001', 7003.00),
  0.00, 'and the last');
select lives_ok($$ select public.start_fiscal_year('10000000-0000-4000-8000-000000002028') $$,
  'and then it starts');
select is((select opening_balance from public.money_accounts
  where fiscal_year_id = '10000000-0000-4000-8000-000000002028' and name = 'Conta Corrente'), 7003.00,
  'each copied account opens with the balance its origin closed with');
select is((select opening_balance from public.money_accounts
  where fiscal_year_id = '10000000-0000-4000-8000-000000002028' and name = 'Fundo de Reserva'), 9000.00,
  'the reserve too, after the transfer out of it');
select throws_like($$ select public.set_fiscal_year_cycles('10000000-0000-4000-8000-000000002028',
  '[{"id": "20000000-0000-4000-8000-000000000103", "start_date": "2027-03-24", "end_date": "2027-04-30"}]') $$,
  '%is frozen%', 'but not once it operates');

-- A new year ----------------------------------------------------------------------------------

select throws_like($$ select public.create_fiscal_year('a0000000-0000-4000-8000-000000000001',
  '10000000-0000-4000-8000-000000002030', 2030, '[]') $$,
  '%at least one cycle%', 'a year cannot be created without cycles');
select is((select count(*) from public.fiscal_years where label = 2030), 0::bigint,
  'and nothing of it is left behind');
select lives_ok($$ select public.create_fiscal_year('a0000000-0000-4000-8000-000000000001',
  '10000000-0000-4000-8000-000000002030', 2030,
  '[{"id": "20000000-0000-4000-8000-000000000301", "start_date": "2029-12-24", "end_date": "2030-01-23"},
    {"id": "20000000-0000-4000-8000-000000000302", "start_date": "2030-01-24", "end_date": "2030-02-23"}]') $$,
  'a year is created with its cycles');
select is((select count(*) from public.cycles where fiscal_year_id = '10000000-0000-4000-8000-000000002030'),
  2::bigint, 'both of them');

reset role;
select is(private.account_balance('30000000-0000-4000-8000-000000000001', '20000000-0000-4000-8000-000000000001'), 7253.00,
  'the balance of cycle 1 counts its adjustment');
select is(private.account_balance('30000000-0000-4000-8000-000000000001', '20000000-0000-4000-8000-000000000002'), 7003.00,
  'and cycle 2''s the paid statement');

select * from finish();
rollback;
