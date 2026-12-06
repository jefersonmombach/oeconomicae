-- One household never sees or changes another's rows, and anonymous clients get nothing.
-- Synthetic data only.
begin;
create extension if not exists pgtap with schema extensions;
select plan(21);

insert into auth.users (id, email, aud, role) values
  ('aaaaaaaa-0000-4000-8000-000000000001', 'alice@example.test', 'authenticated', 'authenticated'),
  ('bbbbbbbb-0000-4000-8000-000000000001', 'bob@example.test', 'authenticated', 'authenticated');
insert into public.households (id, name) values
  ('a0000000-0000-4000-8000-000000000001', 'Casa A'),
  ('b0000000-0000-4000-8000-000000000001', 'Casa B');
insert into public.household_members (household_id, user_id, role) values
  ('a0000000-0000-4000-8000-000000000001', 'aaaaaaaa-0000-4000-8000-000000000001', 'owner'),
  ('b0000000-0000-4000-8000-000000000001', 'bbbbbbbb-0000-4000-8000-000000000001', 'owner');
insert into public.fiscal_years (id, household_id, label) values
  ('1a000000-0000-4000-8000-000000002027', 'a0000000-0000-4000-8000-000000000001', 2027),
  ('1b000000-0000-4000-8000-000000002027', 'b0000000-0000-4000-8000-000000000001', 2027);
insert into public.cycles (id, household_id, fiscal_year_id, start_date, end_date) values
  ('2a000000-0000-4000-8000-000000000001', 'a0000000-0000-4000-8000-000000000001', '1a000000-0000-4000-8000-000000002027', '2026-12-24', '2027-01-23');
insert into public.money_accounts (id, household_id, fiscal_year_id, name, kind, opening_balance) values
  ('3a000000-0000-4000-8000-000000000001', 'a0000000-0000-4000-8000-000000000001', '1a000000-0000-4000-8000-000000002027', 'Conta A', 'checking', 1000.00);

-- As Bob.
set local role authenticated;
select set_config('request.jwt.claims',
  '{"sub":"bbbbbbbb-0000-4000-8000-000000000001","role":"authenticated"}', true);

select results_eq($$ select id from public.households $$,
  $$ values ('b0000000-0000-4000-8000-000000000001'::uuid) $$, 'Bob sees only his household');
select results_eq($$ select household_id from public.household_members $$,
  $$ values ('b0000000-0000-4000-8000-000000000001'::uuid) $$, 'and only its members');
select results_eq($$ select id from public.fiscal_years $$,
  $$ values ('1b000000-0000-4000-8000-000000002027'::uuid) $$, 'and only its fiscal years');
select is_empty($$ select 1 from public.money_accounts $$, 'Alice''s accounts are invisible');
select is_empty($$ select 1 from public.cycles $$, 'Alice''s cycles are invisible');
select is_empty($$ select 1 from public.audit_log where household_id = 'a0000000-0000-4000-8000-000000000001' $$,
  'Alice''s audit log is invisible');

select throws_ok($$ insert into public.fiscal_years (household_id, label)
  values ('a0000000-0000-4000-8000-000000000001', 2030) $$,
  '42501', null, 'Bob cannot write into Alice''s household');
select throws_ok($$ insert into public.money_accounts (household_id, fiscal_year_id, name, kind)
  values ('b0000000-0000-4000-8000-000000000001', '1a000000-0000-4000-8000-000000002027', 'Intruso', 'checking') $$,
  '23503', null, 'nor attach his rows to her fiscal year');
select throws_ok($$ insert into public.cycles (household_id, fiscal_year_id, start_date, end_date, closed_at)
  values ('b0000000-0000-4000-8000-000000000001', '1b000000-0000-4000-8000-000000002027', '2026-12-24', '2027-01-23', now()) $$,
  '42501', null, 'a cycle cannot be inserted closed');

update public.money_accounts set name = 'Hackeado';
delete from public.cycles;
select throws_like($$ select public.start_fiscal_year('1a000000-0000-4000-8000-000000002027') $$,
  '%not found%', 'Bob cannot start Alice''s year');
select throws_like($$ select public.close_cycle('2a000000-0000-4000-8000-000000000001', '3a000000-0000-4000-8000-000000000001', 1000) $$,
  '%not found%', 'nor close her cycle');
select throws_like($$ select public.copy_fiscal_year('1a000000-0000-4000-8000-000000002027',
  '1a000000-0000-4000-8000-000000002028', 2028,
  '[{"id": "2a000000-0000-4000-8000-000000000101", "start_date": "2027-01-24", "end_date": "2027-02-23"}]') $$,
  '%not found%', 'nor copy her year');
select throws_ok($$ select public.create_fiscal_year('a0000000-0000-4000-8000-000000000001',
  '1a000000-0000-4000-8000-000000002029', 2029,
  '[{"id": "2a000000-0000-4000-8000-000000000201", "start_date": "2028-12-24", "end_date": "2029-01-23"}]') $$,
  '42501', null, 'nor create a year in her household');
select throws_like($$ select public.set_fiscal_year_cycles('1a000000-0000-4000-8000-000000002027',
  '[{"id": "2a000000-0000-4000-8000-000000000301", "start_date": "2026-12-24", "end_date": "2027-02-23"}]') $$,
  '%not found%', 'nor replace her cycles');
select throws_ok($$ select private.account_balance('3a000000-0000-4000-8000-000000000001', '2a000000-0000-4000-8000-000000000001') $$,
  '42501', null, 'nor compute her balances');

select isnt(public.create_household('Casa B2'), null, 'Bob can create a household');
select is((select count(*) from public.households), 2::bigint, 'and is its member');

reset role;
select results_eq($$ select name from public.money_accounts $$, $$ values ('Conta A'::text) $$,
  'Alice''s rows are unchanged');
select is((select count(*) from public.cycles), 1::bigint, 'and none were deleted');

-- Anonymous clients.
set local role anon;
select throws_ok($$ select * from public.fiscal_years $$, '42501', null, 'anon cannot read tables');
select throws_ok($$ select public.create_household('Anon') $$, '42501', null, 'nor create households');

select * from finish();
rollback;
