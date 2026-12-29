-- Closing a fiscal year: the last state, once every cycle is closed. The guards already refuse
-- any change to the configuration and the records of a closed year, and only an operating year
-- reopens, so it stays as it is for good. The next year still starts from its closing balances
-- (`start_fiscal_year` reads them and asks only that its cycles are closed).

-- Closes operating fiscal year `p_year`. Only the owner (the `fiscal_years_access` trigger).
create function public.close_fiscal_year(p_year uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_year public.fiscal_years;
  v_open bigint;
begin
  select * into v_year from public.fiscal_years
  where id = p_year and household_id in (select private.user_household_ids())
  for update;
  if not found then
    raise exception 'fiscal year % not found', p_year using errcode = 'P0002';
  end if;
  if v_year.state <> 'operating' then
    raise exception 'fiscal year % is %, only an operating year closes', v_year.label, v_year.state;
  end if;
  select count(*) into v_open from public.cycles where fiscal_year_id = p_year and closed_at is null;
  if v_open > 0 then
    raise exception 'fiscal year % has % open cycle(s); close them first', v_year.label, v_open;
  end if;
  update public.fiscal_years set state = 'closed' where id = p_year;
end;
$$;
revoke all on function public.close_fiscal_year(uuid) from public, anon;
grant execute on function public.close_fiscal_year(uuid) to authenticated;
