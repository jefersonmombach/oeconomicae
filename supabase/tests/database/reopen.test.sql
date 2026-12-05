-- Reopening an operating year to adjust its configuration: only the owner, only until its last
-- cycle ends, nothing recorded meanwhile, and nothing already recorded rewritten. Synthetic
-- data only. The year's cycles are in 2031 and a past year's in 2020, so the test holds on any
-- date until 2031.
begin;
create extension if not exists pgtap with schema extensions;
select plan(28);

insert into auth.users (id, email, aud, role, email_confirmed_at) values
  ('ffffffff-0000-4000-8000-000000000001', 'alice@example.test', 'authenticated', 'authenticated', now()),
  ('ffffffff-0000-4000-8000-000000000002', 'bruno@example.test', 'authenticated', 'authenticated', now());
insert into public.households (id, name) values ('af000000-0000-4000-8000-000000000001', 'Casa A');
insert into public.household_members (household_id, user_id, role) values
  ('af000000-0000-4000-8000-000000000001', 'ffffffff-0000-4000-8000-000000000001', 'owner'),
  ('af000000-0000-4000-8000-000000000001', 'ffffffff-0000-4000-8000-000000000002', 'member');

set local role authenticated;
select set_config('request.jwt.claims', '{"sub":"ffffffff-0000-4000-8000-000000000001","role":"authenticated"}', true);

select public.create_fiscal_year('af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000000001', 2031,
  '[{"id": "2f000000-0000-4000-8000-000000000001", "start_date": "2031-01-01", "end_date": "2031-01-31"},
    {"id": "2f000000-0000-4000-8000-000000000002", "start_date": "2031-02-01", "end_date": "2031-02-28"}]');
insert into public.money_accounts (id, household_id, fiscal_year_id, name, kind, opening_balance) values
  ('3f000000-0000-4000-8000-000000000001', 'af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000000001', 'Conta', 'checking', 1000.00),
  ('3f000000-0000-4000-8000-000000000002', 'af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000000001', 'Reserva', 'checking', 500.00);
insert into public.sections (id, household_id, fiscal_year_id, name, position, display, direction, means_account_id, settlement, budget) values
  ('4f000000-0000-4000-8000-000000000001', 'af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000000001', 'Principal', 0, 'principal_rows', 'both', '3f000000-0000-4000-8000-000000000001', 'on_execute', null),
  ('4f000000-0000-4000-8000-000000000002', 'af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000000001', 'Lazer', 1, 'subsheet', 'out', '3f000000-0000-4000-8000-000000000001', 'immediate', 100.00);
select public.start_fiscal_year('1f000000-0000-4000-8000-000000000001');
insert into public.entries (id, household_id, fiscal_year_id, section_id, date, description, flow, planned) values
  ('5f000000-0000-4000-8000-000000000001', 'af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000000001',
   '4f000000-0000-4000-8000-000000000001', '2031-01-05', 'Luz', 'out', 200.00);

-- Who and when ------------------------------------------------------------------------------

select set_config('request.jwt.claims', '{"sub":"ffffffff-0000-4000-8000-000000000002","role":"authenticated"}', true);
select throws_ok($$ select public.reopen_fiscal_year('1f000000-0000-4000-8000-000000000001') $$, '42501', null,
  'a member does not reopen the year');
select set_config('request.jwt.claims', '{"sub":"ffffffff-0000-4000-8000-000000000001","role":"authenticated"}', true);

-- A year whose last cycle ended does not reopen.
select public.create_fiscal_year('af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000002020', 2020,
  '[{"id": "2f000000-0000-4000-8000-000000002020", "start_date": "2020-01-01", "end_date": "2020-01-31"}]');
insert into public.money_accounts (id, household_id, fiscal_year_id, name, kind, opening_balance) values
  ('3f000000-0000-4000-8000-000000002020', 'af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000002020', 'Conta', 'checking', 0);
insert into public.sections (household_id, fiscal_year_id, name, position, display, direction, means_account_id, settlement) values
  ('af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000002020', 'Principal', 0, 'principal_rows', 'both',
   '3f000000-0000-4000-8000-000000002020', 'on_execute');
select public.start_fiscal_year('1f000000-0000-4000-8000-000000002020');
select throws_like($$ select public.reopen_fiscal_year('1f000000-0000-4000-8000-000000002020') $$,
  '%ended on 2020-01-31%', 'a year reopens only until its last cycle ends');
select throws_like($$ select public.resume_fiscal_year('1f000000-0000-4000-8000-000000000001') $$,
  '%only a reopened year resumes%', 'an operating year does not resume');

select lives_ok($$ select public.reopen_fiscal_year('1f000000-0000-4000-8000-000000000001') $$,
  'the owner reopens the year');
select is((select state::text from public.fiscal_years where id = '1f000000-0000-4000-8000-000000000001'),
  'reopened', 'the year is reopened');
select throws_like($$ select public.reopen_fiscal_year('1f000000-0000-4000-8000-000000000001') $$,
  '%only an operating year reopens%', 'a reopened year does not reopen again');

-- Nothing is recorded meanwhile -------------------------------------------------------------

select throws_like($$ insert into public.entries (household_id, fiscal_year_id, section_id, date, description, flow, planned)
  values ('af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000000001',
          '4f000000-0000-4000-8000-000000000002', '2031-01-06', 'Cinema', 'out', 50.00) $$,
  '%records change only while it is operating%', 'no entry while the year is reopened');
delete from public.fiscal_years where id = '1f000000-0000-4000-8000-000000000001';
select is((select count(*) from public.fiscal_years where id = '1f000000-0000-4000-8000-000000000001'),
  1::bigint, 'a reopened year is not deleted');

-- What the records use keeps its behaviour --------------------------------------------------

select lives_ok($$ update public.money_accounts set name = 'Banco' where id = '3f000000-0000-4000-8000-000000000001' $$,
  'an account in use is renamed');
select throws_like($$ update public.money_accounts set opening_balance = 1.00 where id = '3f000000-0000-4000-8000-000000000001' $$,
  '%is in use%', 'its opening balance does not change');
select throws_like($$ delete from public.money_accounts where id = '3f000000-0000-4000-8000-000000000001' $$,
  '%is in use%', 'nor is it removed');
select lives_ok($$ update public.money_accounts set opening_balance = 700.00 where id = '3f000000-0000-4000-8000-000000000002' $$,
  'an account nothing uses changes');

select lives_ok($$ update public.sections set name = 'Contas', position = 5, display = 'subsheet'
  where id = '4f000000-0000-4000-8000-000000000001' $$, 'a section in use is renamed, moved and shown differently');
select throws_like($$ update public.sections set direction = 'out' where id = '4f000000-0000-4000-8000-000000000001' $$,
  '%is in use%', 'its behaviour does not change');
select throws_like($$ delete from public.sections where id = '4f000000-0000-4000-8000-000000000001' $$,
  '%is in use%', 'nor is it removed');
select lives_ok($$ update public.sections set budget = 150.00, direction = 'both' where id = '4f000000-0000-4000-8000-000000000002' $$,
  'a section nothing uses changes');
select lives_ok($$ insert into public.sections (household_id, fiscal_year_id, name, position, display, direction, means_account_id, settlement)
  values ('af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000000001', 'Saúde', 2, 'subsheet', 'out',
          '3f000000-0000-4000-8000-000000000002', 'immediate') $$, 'a new section is added');
select lives_ok($$ insert into public.recurring_templates (household_id, fiscal_year_id, section_id, description, flow, estimated)
  values ('af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000000001',
          '4f000000-0000-4000-8000-000000000001', 'Água', 'out', 90.00) $$, 'templates change freely');

-- Cycles stay; new ones go after the last ----------------------------------------------------

select throws_like($$ update public.cycles set end_date = '2031-01-30' where id = '2f000000-0000-4000-8000-000000000001' $$,
  '%keeps its cycles%', 'an existing cycle does not move');
select throws_like($$ delete from public.cycles where id = '2f000000-0000-4000-8000-000000000002' $$,
  '%keeps its cycles%', 'nor is it removed');
select throws_like($$ select public.set_fiscal_year_cycles('1f000000-0000-4000-8000-000000000001',
  '[{"id": "2f000000-0000-4000-8000-000000000009", "start_date": "2031-01-01", "end_date": "2031-02-28"}]') $$,
  '%keeps its cycles%', 'the cycles are not replaced');
select throws_like($$ insert into public.cycles (household_id, fiscal_year_id, start_date, end_date)
  values ('af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000000001', '2030-12-01', '2030-12-31') $$,
  '%keeps its cycles%', 'no cycle goes before the others');
select lives_ok($$ select public.set_fiscal_year_cycles('1f000000-0000-4000-8000-000000000001',
  '[{"id": "2f000000-0000-4000-8000-000000000011", "start_date": "2031-01-01", "end_date": "2031-01-31"},
    {"id": "2f000000-0000-4000-8000-000000000012", "start_date": "2031-02-01", "end_date": "2031-02-28"},
    {"id": "2f000000-0000-4000-8000-000000000013", "start_date": "2031-03-01", "end_date": "2031-03-31"}]') $$,
  'a cycle is added after the last');
select is((select array_agg(id::text order by start_date) from public.cycles where fiscal_year_id = '1f000000-0000-4000-8000-000000000001'),
  array['2f000000-0000-4000-8000-000000000001', '2f000000-0000-4000-8000-000000000002', '2f000000-0000-4000-8000-000000000013'],
  'the existing cycles keep their ids; only the new one is inserted');

-- Back in operation ---------------------------------------------------------------------------

update public.sections set settlement = 'on_statement_payment' where id = '4f000000-0000-4000-8000-000000000002';
select throws_like($$ select public.resume_fiscal_year('1f000000-0000-4000-8000-000000000001') $$,
  '%settles on statement payment%', 'an inconsistent configuration does not resume');
update public.sections set settlement = 'immediate' where id = '4f000000-0000-4000-8000-000000000002';
select lives_ok($$ select public.resume_fiscal_year('1f000000-0000-4000-8000-000000000001') $$,
  'the adjusted year resumes');
select is((select state::text from public.fiscal_years where id = '1f000000-0000-4000-8000-000000000001'),
  'operating', 'the year operates again');
select lives_ok($$ insert into public.entries (household_id, fiscal_year_id, section_id, date, description, flow, planned)
  values ('af000000-0000-4000-8000-000000000001', '1f000000-0000-4000-8000-000000000001',
          '4f000000-0000-4000-8000-000000000002', '2031-03-06', 'Cinema', 'out', 50.00) $$,
  'entries are recorded again, in the new cycle too');

select * from finish();
rollback;
