# Especificação de Sistema: Controle Financeiro Familiar (Partidas Dobradas + Visão de Planilha)

Quero desenvolver uma aplicação completa de finanças pessoais/familiares baseada na minha planilha atual (em anexo) e no meu fluxo operacional, mas estruturada sobre uma base contábil rigorosa de **Partidas Dobradas (Método de Luca Pacioli)**.

---

## 1. Arquitetura e Stack Tecnológica

- **Linguagem base:** Rust (workspace organizado com um crate `core` compartilhado contendo toda a lógica de domínio, motor contábil, cálculos de ciclos/orçamentos e parser de faturas).
- **Plataformas:** WebApp (acesso via browser) + Mobile (Android e iOS) usando **Tauri v2** (Web + Mobile compartilhando o mesmo frontend e core em Rust).
- **Backend / Banco de Dados / Auth:** **Supabase**, consumido exclusivamente via API (Auth, PostgREST e **funções RPC em PostgreSQL** para garantir atomicidade ACID nos lançamentos contábeis).
- **Conectividade:** Apenas online (não há requisito de modo offline/sincronização local).
- **Precisão numérica:** Toda aritmética financeira deve usar tipos exatos (`i64` em centavos ou `rust_decimal` no Rust e `NUMERIC(14,2)` no PostgreSQL). Nunca usar ponto flutuante (`f64`).
- **Multi-usuário familiar:** Vários membros da família terão login próprio (Supabase Auth) acessando a mesma base familiar (entidade `Household` / `Family`), protegida por **Row Level Security (RLS)** no Supabase, com auditoria de quem criou/alterou cada lançamento.

---

## 2. Modelo Contábil (Partidas Dobradas)

O motor do sistema deve seguir estritamente o método das partidas dobradas:
- Todo fato contábil gera um lançamento (`JournalEntry`) com 2 ou mais pernas (`JournalLine`) onde $\sum \text{Débitos} = \sum \text{Créditos}$.
- **Tipos de contas:** Ativo, Passivo, Patrimônio Líquido, Receita e Despesa.
- **Múltiplas contas e cartões:** Suporte a várias contas bancárias (Ativo) e vários cartões de crédito (Passivo), cada cartão com seus próprios dias de fechamento e vencimento.
- **Transferências entre contas (ex.: Fundo de Reserva):** Resgates ou aportes entre contas próprias são movimentações **Ativo → Ativo** (não contaminam Receitas nem Despesas no DRE, mas entram na visão de fluxo de caixa da conta corrente).
- **Planos de Contas por Ano:** O sistema deve permitir criar/versionar múltiplos **Planos de Contas** (estruturas de contas contábeis válidas), porém com **apenas um Plano de Contas ativo por ano/exercício**.
- **Separação entre Razão Contábil e Planejamento:**
  - O **Razão Contábil (Ledger)** registra apenas transações reais/efetivadas (ou passivos reais de compras no cartão).
  - **Valores Previstos** e **Orçamentos (Envelopes)** vivem em uma camada de Planejamento/Projeção de Fluxo de Caixa acoplada aos ciclos, sem sujar o balancete contábil com dinheiro ainda não gasto.

---

## 3. Regras de Negócio e Operacionalização (Mapeamento da Planilha)

### 3.1 Ciclos Personalizados (em vez de meses-calendário fixos)
- O controle anual é dividido em **ciclos customizáveis** (ex.: `24/Dez a 27/Jan`, `28/Jan a 24/Fev`, `25/Fev a 26/Mar`), alinhados ao recebimento do salário, fechamento de faturas e gastos de combustível.
- O saldo inicial do primeiro ciclo é informado manualmente para bater com o saldo bancário real (lançamento de abertura contra Patrimônio Líquido). Nos ciclos seguintes, o **Saldo Transferido do Ciclo Anterior** é calculado automaticamente a partir do fechamento do ciclo anterior.

### 3.2 Estrutura da Visão "Planilha" por Ciclo
Além das visões contábeis padrão (Plano de Contas, Razão, Balancete, DRE, Extrato por Conta), o sistema **precisa oferecer uma visão operacional equivalente à minha planilha atual**, dividida em 5 blocos por ciclo:

1. **Principal (Lançamentos Mensais / Recorrentes):**
   - Receitas (salários, aposentadoria, pró-labore), transferências de entrada (ex.: resgate do Fundo de Reserva) e despesas fixas/recorrentes (prestação, luz, água, escola, diaristas, etc.).
   - Cada item tem: `Descrição`, `Executado (check true/false)`, `Entrada/Saída Prevista` e `Entrada/Saída Realizada`.
   - **Fluxo de ajuste:** Itens variáveis (ex.: Luz) nascem com valor estimado (ex.: R$ 400). Quando a conta chega (ex.: R$ 342), atualizo o previsto para R$ 342 e, ao pagar, marco como `Executado` (efetivando o lançamento contábil na conta bancária). Isso garante que o saldo previsto e o realizado convirjam para o saldo bancário real na virada do ciclo.

2. **Envelopes com Orçamento (3 sub-planilhas):**
   - `Gastos Dia-a-Dia - Débito` (gastos no débito/Pix dentro do ciclo atual).
   - `Gastos Dia-a-Dia - Crédito` (gastos avulsos no crédito que cairão na fatura daquele ciclo).
   - `Gastos Combustível` (abastecimentos no ciclo).
   - **Regra do Saldo do Orçamento:** Cada envelope tem um teto (`Orçamento`) e a lista de gastos lançados no dia a dia. Na tabela Principal, aparecem duas linhas para cada envelope:
     - O **Total Gasto** até o momento.
     - O **Saldo Restante do Orçamento**, calculado como $\max(0,\ \text{Orçamento} - \text{Total Gasto})$.
   - Se o gasto ultrapassar o orçamento, o saldo do envelope pode aparecer negativo dentro da sub-planilha (como alerta visual), mas na tabela Principal o saldo restante nunca fica negativo (trava em zero) — logo, o fluxo de caixa previsto sempre reserva $\max(\text{Orçamento},\ \text{Total Gasto})$.

3. **Gastos Cartão - Despesas Parceladas e Assinaturas:**
   - Reúne compras parceladas (ex.: `Palermo - 6/10`) e assinaturas recorrentes no cartão (ex.: `Amazon Prime`, `Meli+`).
   - **Não possui orçamento (envelope)**; soma diretamente no total previsto/realizado da fatura do cartão na tabela Principal.
   - **Parcelamento automático:** Ao cadastrar uma compra parcelada (ex.: R$ 700,00 em 10x), o sistema deve gerar automaticamente as 10 parcelas futuras nos ciclos correspondentes, identificando `1/10`, `2/10`, ..., `10/10` (tratando eventual diferença de centavos na primeira ou última parcela).

### 3.3 Ciclo de Vida do Cartão de Crédito e Conciliação de Fatura
- Compras no cartão feitas durante o ciclo atual entram no **Previsto** da fatura do ciclo de destino (normalmente o próximo ciclo), tanto em `Gastos Dia-a-Dia - Crédito` quanto em `Despesas Parceladas`.
- **Virada de corte (fechamento):** Se uma compra feita perto do fechamento não entrar na fatura do ciclo esperado, o usuário deve conseguir **mover facilmente esse lançamento para o ciclo/fatura seguinte**.
- **Conciliação com PDF da Fatura:**
  - Fase inicial: conciliação manual (marcar itens conferidos com a fatura, ajustar diferenças, mover itens não faturados para o próximo ciclo e, ao pagar a fatura, efetivar o pagamento no Realizado).
  - Evolução prevista desde a arquitetura: **importação do PDF da fatura do cartão**, extração dos lançamentos e tentativa de **conciliação automática** (matching por valor/data/descrição) com os itens lançados no sistema, **sempre exigindo revisão e aprovação explícita ("OK") do usuário** antes de efetivar.

---

## 4. O que espero de você agora (Claude Code)

Antes de sair escrevendo código, quero que você:
1. Analise a planilha anexada (se disponível) e esta especificação, apontando qualquer lacuna ou risco de modelagem.
2. Proponha a **arquitetura detalhada do repositório** (workspace Rust, estrutura do frontend Tauri v2 para Web/Android/iOS, e estrutura de migrations/RPCs no Supabase).
3. Desenhe o **Schema do Banco de Dados (PostgreSQL/Supabase)** cobrindo: famílias/usuários (RLS), planos de contas anuais, contas contábeis, ciclos customizados, lançamentos contábeis (partidas dobradas via RPC), orçamentos/envelopes, parcelamentos e conciliação de faturas.
4. Sugira um **plano de implementação em fases (MVP → completo)** para executarmos passo a passo.

Fique à vontade para fazer perguntas técnicas antes de começarmos a Fase 1.
