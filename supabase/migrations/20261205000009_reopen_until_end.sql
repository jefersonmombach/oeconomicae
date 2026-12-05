-- A year reopens until its last cycle ends, not only during the calendar year of its label
-- (decided by the owner on 2026-12-05, docs/sheets/gemini.md §5): the year 2027, which starts
-- in December 2026, can be adjusted before it starts too.

-- Reopens operating fiscal year `p_year` to adjust its configuration, until its last cycle ends
-- (today in Brazil's official time; the app is for Brazilian households). Only the owner (the
-- `fiscal_years_access` trigger).
create or replace function public.reopen_fiscal_year(p_year uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_year public.fiscal_years;
  v_today date := (now() at time zone 'America/Sao_Paulo')::date;
  v_end date;
begin
  select * into v_year from public.fiscal_years
  where id = p_year and household_id in (select private.user_household_ids())
  for update;
  if not found then
    raise exception 'fiscal year % not found', p_year using errcode = 'P0002';
  end if;
  if v_year.state <> 'operating' then
    raise exception 'fiscal year % is %, only an operating year reopens', v_year.label, v_year.state;
  end if;
  select max(end_date) into v_end from public.cycles where fiscal_year_id = p_year;
  if v_today > v_end then
    raise exception 'fiscal year % ended on %; it reopens only until its last cycle ends', v_year.label, v_end;
  end if;
  update public.fiscal_years set state = 'reopened' where id = p_year;
end;
$$;
