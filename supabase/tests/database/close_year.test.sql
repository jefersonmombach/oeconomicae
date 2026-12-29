-- Closing a fiscal year: only the owner, only an operating year with every cycle closed, and
-- for good. The next year still starts from its closing balance. Synthetic data only; the
-- cycles are in 2031, so the year could still reopen by date if it were not closed.
begin;
create extension if not exists pgtap with schema extensions;
select plan(18);

insert into auth.users (id, email, aud, role, email_confirmed_at) values
  ('eeeeeeee-0000-4000-8000-000000000001', 'alice@example.test', 'authenticated', 'authenticated', now()),
  ('eeeeeeee-0000-4000-8000-000000000002', 'bruno@example.test', 'authenticated', 'authenticated', now()),
  ('eeeeeeee-0000-4000-8000-000000000003', 'carla@example.test', 'authenticated', 'authenticated', now());
insert into public.households (id, name) values
  ('ae000000-0000-4000-8000-000000000001', 'Casa A'),
  ('ae000000-0000-4000-8000-000000000002', 'Casa B');
insert into public.household_members (household_id, user_id, role) values
  ('ae000000-0000-4000-8000-000000000001', 'eeeeeeee-0000-4000-8000-000000000001', 'owner'),
  ('ae000000-0000-4000-8000-000000000001', 'eeeeeeee-0000-4000-8000-000000000002', 'member'),
  ('ae000000-0000-4000-8000-000000000002', 'eeeeeeee-0000-4000-8000-000000000003', 'owner');

set local role authenticated;
select set_config('request.jwt.claims', '{"sub":"eeeeeeee-0000-4000-8000-000000000001","role":"authenticated"}', true);

select public.create_fiscal_year('ae000000-0000-4000-8000-000000000001', '1e000000-0000-4000-8000-000000000001', 2031,
  '[{"id": "2e000000-0000-4000-8000-000000000001", "start_date": "2031-01-01", "end_date": "2031-01-31"},
    {"id": "2e000000-0000-4000-8000-000000000002", "start_date": "2031-02-01", "end_date": "2031-02-28"}]');
insert into public.money_accounts (id, household_id, fiscal_year_id, name, kind, opening_balance) values
  ('3e000000-0000-4000-8000-000000000001', 'ae000000-0000-4000-8000-000000000001', '1e000000-0000-4000-8000-000000000001', 'Conta', 'checking', 1000.00);
insert into public.sections (id, household_id, fiscal_year_id, name, position, display, direction, means_account_id, settlement) values
  ('4e000000-0000-4000-8000-000000000001', 'ae000000-0000-4000-8000-000000000001', '1e000000-0000-4000-8000-000000000001', 'Principal', 0, 'principal_rows', 'both', '3e000000-0000-4000-8000-000000000001', 'on_execute');

-- When ----------------------------------------------------------------------------------------

select throws_like($$ select public.close_fiscal_year('1e000000-0000-4000-8000-000000000001') $$,
  '%only an operating year closes%', 'a configuring year does not close');
select public.start_fiscal_year('1e000000-0000-4000-8000-000000000001');
insert into public.entries (id, household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned, settled_amount, settled_at) values
  ('5e000000-0000-4000-8000-000000000001', 'ae000000-0000-4000-8000-000000000001', '1e000000-0000-4000-8000-000000000001',
   '2e000000-0000-4000-8000-000000000001', '4e000000-0000-4000-8000-000000000001', '2031-01-05', 'Luz', 'out', 200.00, 200.00, '2031-01-05');
select throws_like($$ select public.close_fiscal_year('1e000000-0000-4000-8000-000000000001') $$,
  '%has 2 open cycle%', 'nor one with every cycle open');
select public.close_cycle('2e000000-0000-4000-8000-000000000001', '3e000000-0000-4000-8000-000000000001', 800.00);
select throws_like($$ select public.close_fiscal_year('1e000000-0000-4000-8000-000000000001') $$,
  '%has 1 open cycle%', 'nor with the last one open');
select public.close_cycle('2e000000-0000-4000-8000-000000000002', '3e000000-0000-4000-8000-000000000001', 800.00);
select public.reopen_fiscal_year('1e000000-0000-4000-8000-000000000001');
select throws_like($$ select public.close_fiscal_year('1e000000-0000-4000-8000-000000000001') $$,
  '%only an operating year closes%', 'nor a reopened one');
select public.resume_fiscal_year('1e000000-0000-4000-8000-000000000001');

-- Who -----------------------------------------------------------------------------------------

select set_config('request.jwt.claims', '{"sub":"eeeeeeee-0000-4000-8000-000000000002","role":"authenticated"}', true);
select throws_ok($$ select public.close_fiscal_year('1e000000-0000-4000-8000-000000000001') $$, '42501', null,
  'a member does not close the year');
select set_config('request.jwt.claims', '{"sub":"eeeeeeee-0000-4000-8000-000000000003","role":"authenticated"}', true);
select throws_ok($$ select public.close_fiscal_year('1e000000-0000-4000-8000-000000000001') $$, 'P0002', null,
  'nor does the owner of another household');
reset role;
set local role anon;
select throws_ok($$ select public.close_fiscal_year('1e000000-0000-4000-8000-000000000001') $$, '42501', null,
  'nor anyone without a sign-in');
reset role;
set local role authenticated;
select set_config('request.jwt.claims', '{"sub":"eeeeeeee-0000-4000-8000-000000000001","role":"authenticated"}', true);
select is((select state::text from public.fiscal_years where id = '1e000000-0000-4000-8000-000000000001'),
  'operating', 'every refusal left it operating');

select lives_ok($$ select public.close_fiscal_year('1e000000-0000-4000-8000-000000000001') $$,
  'the owner closes the year once every cycle is closed');
select is((select state::text from public.fiscal_years where id = '1e000000-0000-4000-8000-000000000001'),
  'closed', 'the year is closed');

-- For good ------------------------------------------------------------------------------------

select throws_like($$ select public.close_fiscal_year('1e000000-0000-4000-8000-000000000001') $$,
  '%only an operating year closes%', 'it does not close twice');
select throws_like($$ select public.reopen_fiscal_year('1e000000-0000-4000-8000-000000000001') $$,
  '%only an operating year reopens%', 'it does not reopen');
select throws_like($$ insert into public.budgets (household_id, fiscal_year_id, cycle_id, section_id, amount)
  values ('ae000000-0000-4000-8000-000000000001', '1e000000-0000-4000-8000-000000000001',
          '2e000000-0000-4000-8000-000000000002', '4e000000-0000-4000-8000-000000000001', 50.00) $$,
  '%records change only while it is operating%', 'nothing is recorded in it');
select throws_like($$ update public.money_accounts set name = 'Banco' where id = '3e000000-0000-4000-8000-000000000001' $$,
  '%is frozen%', 'its configuration does not change');
delete from public.fiscal_years where id = '1e000000-0000-4000-8000-000000000001';
select is((select count(*) from public.fiscal_years where id = '1e000000-0000-4000-8000-000000000001'),
  1::bigint, 'it is not deleted');

-- The next year -------------------------------------------------------------------------------

select lives_ok($$ select public.copy_fiscal_year('1e000000-0000-4000-8000-000000000001', '1e000000-0000-4000-8000-000000002032', 2032,
  '[{"id": "2e000000-0000-4000-8000-000000002032", "start_date": "2031-03-01", "end_date": "2031-03-31"}]') $$,
  'a closed year is copied to the next one');
select lives_ok($$ select public.start_fiscal_year('1e000000-0000-4000-8000-000000002032') $$,
  'which starts');
select is((select opening_balance from public.money_accounts where fiscal_year_id = '1e000000-0000-4000-8000-000000002032'),
  800.00, 'from its closing balance');

select * from finish();
rollback;
