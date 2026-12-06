# Spreadsheet parity

Status: **inventory done, nothing implemented** · Last reviewed: 2026-12-02

What the spreadsheet does, in our own words, and the feature that replaces each part. The
**source of truth for behaviour** is `docs/sheets/gemini.md` (with its decisions in section 5)
and `docs/sheets/original.txt`. The spreadsheet itself (`docs/sheets/Financas_2027_Bradesco.xlsx`
/ `.ods`, gitignored, never committed) is the reference for the current workflow; where it differs
from `gemini.md`, `gemini.md` wins.

## Rules

- **Structure only, never values.** Tab names, what rows and columns mean, what formulas compute.
  No amounts, balances, account numbers, or names of people, employers or merchants.
- Every block below becomes a **configured section** (`gemini.md` §2.2); the Feature column gives
  its attributes. Parity means the app, configured this way, does what the spreadsheet does. The spreadsheet is **not imported**: the app
  starts from zero.
- Parity tests use a **synthetic household** with the same structure and made-up numbers.

## Workbook

- One file per year and bank account (`Financas_<year>_<bank>`). Originally a Google Sheet (the
  title uses the Apps Script function `getCurrentSheetName()`, which breaks in Excel and
  LibreOffice); `.xlsx` and `.ods` exports have the same structure.
- **Capa** (cover): title, household members, fiscal year.
- **12 cycle tabs**, named by date range (`24-Dez à 27-Jan`, `28-Jan à 24-Fev`, …,
  `29-Nov à 31-Dez`). Each has the same blocks, but row positions differ from tab to tab.
- The 2027 cycles have a gap (28-Jul is in no tab) and overlaps (27–28-Ago in two tabs; the last
  cycle ends 31-Dez while next year's first starts 24-Dez).

## Cycle tab blocks

| # | Block | Columns | Behaviour | Feature | Status |
|---|---|---|---|---|---|
| 1 | Header | — | `Capa title - tab name / fiscal year` | cycle title | missing |
| 2 | Saldo Transferido do Mês Anterior | Entrada Prev., Entrada Realiz. | first cycle: typed (= bank balance); later: previous tab's "Saldo à Transferir" | opening entry (first cycle) and carried balance | missing |
| 3 | Lançamentos Mensais (Principal) | Histórico, Executado (check), Entrada Prev., Saída Prev., Entrada Realiz., Saída Realiz. | Realiz. = `if(Executado, Prev., "")`; income, transfers in and fixed/recurring expenses; items vary per cycle | Principal section (`principal_rows`, settles on Executado); items from recurring templates | missing |
| 4 | Gastos com Cartão de Crédito e Sub-Planilhas com Orçamento | Saída Prev., Saída Realiz. | one row per sub-sheet: Crédito (Prev. total, Realiz. total), Parceladas (Prev., Realiz.), Combustível (total in both), Débito (total in both) | block totals in the cycle view | missing |
| 5 | Saldos dos Orçamentos | Saída Prev. | per budgeted block (Débito, Crédito, Combustível): `max(0, Orçamento − Total)` | budget reserve of each section with a budget | missing |
| 6 | Total | all four | sums of rows 3–5 | cycle totals | missing |
| 7 | Saldo do Mês | Prev., Realiz. | `Saldo Transferido + Entradas − Saídas` | cycle balance, planned and actual | missing |
| 8 | Poupança, Saldo à Transferir | Prev., Realiz. | sweeps a positive balance to "Poupança" | **dropped** (gemini.md §5): the whole balance carries over | n/a |
| 9 | Gastos Dia-a-Dia - Débito | Histórico, Previsto | Orçamento; Total = sum; Saldo = Orçamento − Total (may go negative) | section: subsheet, checking, settles immediately, with budget | missing |
| 10 | Gastos Dia-a-Dia - Crédito | Histórico, Previsto, Realizado | Orçamento; Total Prev./Realiz.; Saldo = Orçamento − Total Prev. | section: subsheet, card, settles on statement payment, with budget; purchases in cycle N count against cycle N+1's budget (open statement) | missing |
| 11 | Gastos Cartão - Despesas Parceladas | Histórico, Previsto, Realizado | no budget; installments as text (`6/10`, `x/10`), some values computed inline (`=price/2`); subscriptions too | section: subsheet, card, settles on statement payment, no budget, installments allowed; subscriptions as card templates | missing |
| 12 | Gastos Combustível | Histórico, Realizado | Orçamento; Total; Saldo | section: subsheet, checking, settles immediately, with budget | missing |

## Known spreadsheet defects (not carried over)

| Defect | In the system |
|---|---|
| The mortgage and reserve-fund rows of block 3 have no Realizado formula, so ticking them changes nothing | every executed item counts; the reserve fund is a transfer from its own asset account |
| Cycle gap and overlaps | cycles are contiguous and validated |
| No dates on any entry | every entry has a date, only informative; it belongs to the cycle it was recorded in |
| Installment numbers are free text | installment plans generate numbered parcels |

## Workflows (from original.txt)

1. New year: create the cycles; type the opening balance to match the bank account.
2. Each cycle starts with estimated amounts for recurring items. When a bill arrives, the
   estimate is corrected; when it is paid, the item is ticked (executed).
3. Debit and fuel spending is entered as it happens and reduces the section's budget.
4. Credit purchases made in the current cycle are entered in the **next** cycle's Crédito or
   Parceladas block, as planned.
5. When the card statement arrives, the planned credit items are checked against it; the totals
   must match. A purchase made just before closing that the statement did not include moves to
   the following statement. When the statement is paid, the actual amounts are filled in.
6. Budgets can go negative inside their block; in the Principal block their reserve never goes
   below zero.

## Status summary

0 of 11 blocks done (block 8 is dropped). Parity = done blocks / 11, plus the defects table.

## Revision history

- 2026-12-02: blocks mapped to configured sections (no double entry).
- 2026-12-02: all card items post on statement payment.
- 2026-12-02: no import; parcels post on statement payment.
- 2026-12-02: inventory from `Financas_2027_Bradesco` and `docs/sheets/`; defects table added.
- 2026-12-02: template created.
