-- Household members: invitations by verified e-mail, what members may change, and who created
-- and changed each entry. Synthetic data only.
begin;
create extension if not exists pgtap with schema extensions;
select plan(27);

insert into auth.users (id, email, aud, role, email_confirmed_at) values
  ('eeeeeeee-0000-4000-8000-000000000001', 'alice@example.test', 'authenticated', 'authenticated', now()),
  ('eeeeeeee-0000-4000-8000-000000000002', 'bruno@example.test', 'authenticated', 'authenticated', now()),
  ('eeeeeeee-0000-4000-8000-000000000003', 'carla@example.test', 'authenticated', 'authenticated', null),
  ('eeeeeeee-0000-4000-8000-000000000004', 'davi@example.test', 'authenticated', 'authenticated', now());

set local role authenticated;
-- Alice, the owner, sets up her household and an operating year.
select set_config('request.jwt.claims', '{"sub":"eeeeeeee-0000-4000-8000-000000000001","role":"authenticated"}', true);
create temporary table ids on commit drop as select public.create_household('Casa A') as household;
grant select on ids to authenticated;
select is((select email from public.household_members), 'alice@example.test', 'the owner is listed with her e-mail');
select public.create_fiscal_year((select household from ids), '1e000000-0000-4000-8000-000000002027', 2027,
  '[{"id": "2e000000-0000-4000-8000-000000000001", "start_date": "2026-12-24", "end_date": "2027-01-23"},
    {"id": "2e000000-0000-4000-8000-000000000002", "start_date": "2027-01-24", "end_date": "2027-02-23"}]');
insert into public.money_accounts (id, household_id, fiscal_year_id, name, kind, opening_balance)
select '3e000000-0000-4000-8000-000000000001', household, '1e000000-0000-4000-8000-000000002027', 'Conta', 'checking', 1000.00 from ids;
insert into public.sections (id, household_id, fiscal_year_id, name, position, display, direction, means_account_id, settlement)
select '4e000000-0000-4000-8000-000000000001', household, '1e000000-0000-4000-8000-000000002027', 'Principal', 0,
  'principal_rows', 'both', '3e000000-0000-4000-8000-000000000001', 'on_execute' from ids;
select public.start_fiscal_year('1e000000-0000-4000-8000-000000002027');

-- Invitations ---------------------------------------------------------------------------------

select isnt(public.invite_member(' Bruno@Example.test '), null, 'the owner invites by e-mail');
select throws_like($$ select public.invite_member('bruno@example.test') $$, '%already invited%',
  'once per e-mail (compared in lower case)');
select throws_like($$ select public.invite_member('alice@example.test') $$, '%already a member%',
  'and never a member');
select isnt(public.invite_member('carla@example.test'), null, 'Carla is invited too');

select set_config('request.jwt.claims', '{"sub":"eeeeeeee-0000-4000-8000-000000000003","role":"authenticated"}', true);
select is((select count(*) from public.my_invites()), 0::bigint, 'an unverified e-mail sees no invitation');
select throws_like(format($$ select public.accept_invite(%L) $$,
    (select id from public.household_invites limit 1)),
  '%confirm your e-mail%', 'nor accepts one');

select set_config('request.jwt.claims', '{"sub":"eeeeeeee-0000-4000-8000-000000000002","role":"authenticated"}', true);
select results_eq($$ select household_name, invited_by from public.my_invites() $$,
  $$ values ('Casa A'::text, 'alice@example.test'::text) $$, 'Bruno sees his invitation and who sent it');
select is((select count(*) from public.households), 0::bigint, 'but not the household yet');
select throws_like($$ select public.invite_member('davi@example.test') $$, '%only the household owner%',
  'someone outside the household invites no one');
create temporary table bruno_invite on commit drop as select id from public.my_invites();
select lives_ok($$ select public.accept_invite((select id from bruno_invite)) $$, 'Bruno accepts');
select is((select count(*) from public.households), 1::bigint, 'and sees the household');
select is((select count(*) from public.household_members), 2::bigint, 'with both members');
select is((select count(*) from public.household_invites), 1::bigint, 'his invitation is gone, Carla''s waits');

-- What a member may do --------------------------------------------------------------------------

select lives_ok($$ insert into public.entries (id, household_id, fiscal_year_id, cycle_id, section_id, date, description, flow, planned)
  select '5e000000-0000-4000-8000-000000000001', household, '1e000000-0000-4000-8000-000000002027',
    '2e000000-0000-4000-8000-000000000001', '4e000000-0000-4000-8000-000000000001', '2027-01-05', 'Luz', 'out',
    180.00 from ids $$,
  'a member records entries');
select is((select created_by from public.entries), 'eeeeeeee-0000-4000-8000-000000000002'::uuid,
  'the entry knows who created it');
select throws_ok($$ insert into public.money_accounts (household_id, fiscal_year_id, name, kind)
  select household, '1e000000-0000-4000-8000-000000002027', 'Outra', 'checking' from ids $$,
  '42501', null, 'a member does not configure the year');
select throws_ok($$ select public.close_cycle('2e000000-0000-4000-8000-000000000001',
  '3e000000-0000-4000-8000-000000000001', 1000.00) $$, '42501', null, 'nor close a cycle');
select throws_ok($$ update public.households set name = 'Outra' $$, '42501', null, 'nor rename the household');
select throws_like($$ select public.invite_member('davi@example.test') $$, '%only the household owner%',
  'nor invite');
select throws_like($$ select public.remove_member('eeeeeeee-0000-4000-8000-000000000001') $$,
  '%only the household owner%', 'nor remove anyone');
select throws_like($$ select public.accept_invite((select id from bruno_invite)) $$, '%not found%',
  'an invitation is used once');

-- The owner changes the member's entry; the creator stays whatever the client sends.
select set_config('request.jwt.claims', '{"sub":"eeeeeeee-0000-4000-8000-000000000001","role":"authenticated"}', true);
update public.entries set planned = 175.40, created_by = 'eeeeeeee-0000-4000-8000-000000000001',
  updated_by = 'eeeeeeee-0000-4000-8000-000000000004';
select results_eq($$ select created_by, updated_by from public.entries $$,
  $$ values ('eeeeeeee-0000-4000-8000-000000000002'::uuid, 'eeeeeeee-0000-4000-8000-000000000001'::uuid) $$,
  'the entry keeps its creator and records who changed it');
select throws_like($$ select public.remove_member('eeeeeeee-0000-4000-8000-000000000001') $$, '%not found%',
  'the owner cannot remove herself');
select lives_ok($$ select public.remove_member('eeeeeeee-0000-4000-8000-000000000002') $$, 'the owner removes Bruno');

select set_config('request.jwt.claims', '{"sub":"eeeeeeee-0000-4000-8000-000000000002","role":"authenticated"}', true);
select is((select count(*) from public.entries), 0::bigint, 'who leaves sees nothing more');

reset role;
select is((select count(*) from public.audit_log where table_name = 'household_members'), 3::bigint,
  'joining and leaving are audited');

select * from finish();
rollback;
