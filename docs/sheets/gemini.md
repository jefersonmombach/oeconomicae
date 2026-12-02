# Especificação de Sistema: Controle Financeiro Familiar (Partidas Dobradas + Visão de Planilha)

Quero desenvolver uma aplicação completa de finanças pessoais/familiares baseada na minha planilha atual (em anexo) e no meu fluxo operacional, mas estruturada sobre uma base contábil rigorosa de **Partidas Dobradas (Método de Luca Pacioli)**.

---

## 1. Arquitetura e Stack Tecnológica

- **Linguagem base:** Rust (workspace organizado com um crate `core` compartilhado contendo toda a lógica de domínio, motor contábil, cálculos de ciclos/orçamentos e parser de faturas).
- **Plataformas:** WebApp (acesso via browser) + Android, com a interface também em Rust usando **egui/eframe**: o mesmo código compila para WebAssembly (web) e para Android. Não haverá versão iOS. O build desktop existe só para desenvolvimento. Sem Tauri, Electron ou webview.
- **Backend / Banco de Dados / Auth:** **Supabase**, consumido exclusivamente via API (Auth, PostgREST e **funções RPC em PostgreSQL** para garantir atomicidade ACID nos lançamentos contábeis). As regras de negócio ficam no Rust; a RPC grava o lançamento com todas as pernas numa transação, e o banco recusa um lançamento cujos débitos e créditos não se igualem.
- **Conectividade:** Apenas online (não há requisito de modo offline/sincronização local).
- **Precisão numérica:** Toda aritmética financeira usa centavos inteiros no Rust e `NUMERIC(14,2)` no PostgreSQL. Nunca usar ponto flutuante (`f64`). Só reais (BRL) por enquanto.
- **Multi-usuário familiar:** Vários membros da família terão login próprio (Supabase Auth) acessando a mesma base familiar (entidade `Household` / `Family`), protegida por **Row Level Security (RLS)** no Supabase, com auditoria de quem criou/alterou cada lançamento.

---

## 2. Modelo Contábil (Partidas Dobradas)

O motor do sistema deve seguir estritamente o método das partidas dobradas:
- Todo fato contábil gera um lançamento (`JournalEntry`) com 2 ou mais pernas (`JournalLine`) onde $\sum \text{Débitos} = \sum \text{Créditos}$.
- **Tipos de contas:** Ativo, Passivo, Patrimônio Líquido, Receita e Despesa.
- **Múltiplas contas e cartões:** Suporte a várias contas bancárias (Ativo) e vários cartões de crédito (Passivo), cada cartão com seus próprios dias de fechamento e vencimento. No início bastam a conta corrente Bradesco e um cartão, mais a conta de Ativo **Fundo de Reserva** (outra conta corrente, sem controle de extrato), de onde vêm os resgates.
- **Transferências entre contas (ex.: Fundo de Reserva):** Resgates ou aportes entre contas próprias são movimentações **Ativo → Ativo** (não contaminam Receitas nem Despesas no DRE, mas entram na visão de fluxo de caixa da conta corrente).
- **Planos de Contas por Ano:** O sistema deve permitir criar/versionar múltiplos **Planos de Contas** (estruturas de contas contábeis válidas), porém com **apenas um Plano de Contas ativo por ano/exercício**. O **exercício é o conjunto dos ciclos do ano**, não o ano civil: o exercício 2027 começa no primeiro ciclo (24-Dez-2026) e termina no último. Um lançamento de 26-Dez-2026 pertence ao exercício 2027.
- **Separação entre Razão Contábil e Planejamento:**
  - O **Razão Contábil (Ledger)** registra apenas transações reais/efetivadas. Compras no cartão (avulsas, parcelas e assinaturas) entram no razão **no pagamento da fatura**, quando o valor sai da conta bancária; até lá ficam no planejamento.
  - **Valores Previstos** e **Orçamentos (Envelopes)** vivem em uma camada de Planejamento/Projeção de Fluxo de Caixa acoplada aos ciclos, sem sujar o balancete contábil com dinheiro ainda não gasto.

---

## 3. Regras de Negócio e Operacionalização (Mapeamento da Planilha)

### 3.1 Ciclos Personalizados (em vez de meses-calendário fixos)
- O controle anual é dividido em **ciclos customizáveis** (ex.: `24/Dez a 27/Jan`, `28/Jan a 24/Fev`, `25/Fev a 26/Mar`), alinhados ao recebimento do salário, fechamento de faturas e gastos de combustível.
- Os ciclos de um exercício são **contíguos e não se sobrepõem**: cada dia pertence a exatamente um ciclo. (A planilha 2027 tem falhas nisso, por exemplo 28-Jul fora de qualquer aba e 27–28-Ago em duas; o sistema não deve permitir.)
- **Todo lançamento tem data**; o ciclo é derivado da data. (A planilha não registra datas, só o ciclo.)
- O saldo inicial do primeiro ciclo é informado manualmente para bater com o saldo bancário real (lançamento de abertura contra Patrimônio Líquido). Nos ciclos seguintes, o **Saldo Transferido do Ciclo Anterior** é calculado automaticamente a partir do fechamento do ciclo anterior. O saldo passa inteiro: a antiga linha "Poupança" da planilha (que separava a sobra do mês) não é mais usada e não entra no sistema.

### 3.2 Estrutura da Visão "Planilha" por Ciclo
Além das visões contábeis padrão (Plano de Contas, Razão, Balancete, DRE, Extrato por Conta), o sistema **precisa oferecer uma visão operacional equivalente à minha planilha atual**, dividida em 5 blocos por ciclo:

1. **Principal (Lançamentos Mensais / Recorrentes):**
   - Receitas (salários, aposentadoria, pró-labore), transferências de entrada (ex.: resgate do Fundo de Reserva) e despesas fixas/recorrentes (prestação, luz, água, escola, diaristas, etc.).
   - Cada item tem: `Descrição`, `Executado (check true/false)`, `Entrada/Saída Prevista` e `Entrada/Saída Realizada`.
   - **Fluxo de ajuste:** Itens variáveis (ex.: Luz) nascem com valor estimado (ex.: R$ 400). Quando a conta chega (ex.: R$ 342), atualizo o previsto para R$ 342 e, ao pagar, marco como `Executado` (efetivando o lançamento contábil na conta bancária). Isso garante que o saldo previsto e o realizado convirjam para o saldo bancário real na virada do ciclo.
   - O **Realizado não é digitado à parte**: é o valor efetivado ao marcar `Executado` (na planilha, `Realizado = se(Executado; Previsto)`).
   - Os itens mudam de um ciclo para outro (entram e saem linhas). Itens recorrentes vêm de **modelos** que geram uma instância por ciclo, editável naquele ciclo.
   - Todos os itens efetivados entram no Realizado, inclusive a Prestação (na planilha as linhas da Prestação e do Fundo de Reserva não tinham a fórmula do Realizado, o que era um erro). O resgate do Fundo de Reserva é uma transferência da conta Fundo de Reserva para a conta corrente.

2. **Envelopes com Orçamento (3 sub-planilhas):**
   - `Gastos Dia-a-Dia - Débito` (gastos no débito/Pix dentro do ciclo atual).
   - `Gastos Dia-a-Dia - Crédito` (gastos avulsos no crédito que cairão na fatura daquele ciclo).
   - `Gastos Combustível` (abastecimentos no ciclo).
   - **Regra do Saldo do Orçamento:** Cada envelope tem um teto (`Orçamento`) e a lista de gastos lançados no dia a dia. Na tabela Principal, aparecem duas linhas para cada envelope:
     - O **Total Gasto** até o momento.
     - O **Saldo Restante do Orçamento**, calculado como $\max(0,\ \text{Orçamento} - \text{Total Gasto})$.
   - Se o gasto ultrapassar o orçamento, o saldo do envelope pode aparecer negativo dentro da sub-planilha (como alerta visual), mas na tabela Principal o saldo restante nunca fica negativo (trava em zero) — logo, o fluxo de caixa previsto sempre reserva $\max(\text{Orçamento},\ \text{Total Gasto})$.
   - Gastos de `Débito` e `Combustível` são efetivados no razão quando lançados (não há check `Executado`): o dinheiro já saiu. Gastos de `Crédito` entram no envelope na hora (o saldo do envelope cai na hora) e no razão só no pagamento da fatura.
   - **Envelope de Crédito da fatura aberta:** o envelope `Crédito` de um ciclo reúne as compras da fatura paga naquele ciclo, feitas no ciclo anterior. Durante o ciclo atual, as compras no crédito consomem o envelope do **ciclo seguinte** (o da fatura aberta), e o app mostra quanto resta nele. Mover uma compra para a fatura seguinte move o valor para o envelope seguinte.

3. **Gastos Cartão - Despesas Parceladas e Assinaturas:**
   - Reúne compras parceladas (ex.: `Palermo - 6/10`) e assinaturas recorrentes no cartão (ex.: `Amazon Prime`, `Meli+`).
   - **Não possui orçamento (envelope)**; soma diretamente no total previsto/realizado da fatura do cartão na tabela Principal.
   - **Parcelamento automático:** Ao cadastrar uma compra parcelada (ex.: R$ 700,00 em 10x), o sistema deve gerar automaticamente as 10 parcelas futuras nos ciclos correspondentes, identificando `1/10`, `2/10`, ..., `10/10`. A diferença de centavos fica na primeira parcela.
   - **Contabilização por parcela:** cada parcela (e cada assinatura) entra no razão **no pagamento da fatura**, quando o valor sai da conta bancária: despesa da parcela (R$ 70 no exemplo) contra o passivo do cartão, quitado pelo pagamento. A conferência da fatura vem antes e só corrige os valores previstos. O total da compra e as parcelas futuras ficam na camada de planejamento.
   - Assinaturas (ex.: `Amazon Prime`) são modelos recorrentes no cartão, sem número de parcelas.

### 3.3 Ciclo de Vida do Cartão de Crédito e Conciliação de Fatura
- Compras no cartão feitas durante o ciclo atual entram no **Previsto** da fatura do ciclo de destino (normalmente o próximo ciclo), tanto em `Gastos Dia-a-Dia - Crédito` quanto em `Despesas Parceladas`.
- **Virada de corte (fechamento):** Se uma compra feita perto do fechamento não entrar na fatura do ciclo esperado, o usuário deve conseguir **mover facilmente esse lançamento para a fatura seguinte**. Mover muda a fatura (e o envelope) à qual o item pertence; a data da compra não muda. Cada cartão tem suas faturas (fechamento, vencimento, valor), separadas dos ciclos.
- **Conciliação com PDF da Fatura:**
  - Fase inicial: conciliação manual (marcar itens conferidos com a fatura, ajustar diferenças, mover itens não faturados para o próximo ciclo e, ao pagar a fatura, efetivar o pagamento no Realizado).
  - Evolução prevista desde a arquitetura: **importação do PDF da fatura do cartão**, extração dos lançamentos e tentativa de **conciliação automática** (matching por valor/data/descrição) com os itens lançados no sistema, **sempre exigindo revisão e aprovação explícita ("OK") do usuário** antes de efetivar.

---

## 4. O que espero de você agora (Claude Code)

Antes de sair escrevendo código, quero que você:
1. Analise a planilha anexada (se disponível) e esta especificação, apontando qualquer lacuna ou risco de modelagem.
2. Proponha a **arquitetura detalhada do repositório** (workspace Rust, estrutura do frontend egui para Web e Android, e estrutura de migrations/RPCs no Supabase).
3. Desenhe o **Schema do Banco de Dados (PostgreSQL/Supabase)** cobrindo: famílias/usuários (RLS), planos de contas anuais, contas contábeis, ciclos customizados, lançamentos contábeis (partidas dobradas via RPC), orçamentos/envelopes, parcelamentos e conciliação de faturas.
4. Sugira um **plano de implementação em fases (MVP → completo)** para executarmos passo a passo.

Fique à vontade para fazer perguntas técnicas antes de começarmos a Fase 1.

---

## 5. Decisões registradas

- 2026-12-02:
  - Interface em egui/eframe (web e Android), não Tauri v2. Sem versão iOS.
  - Apenas online, como na seção 1.
  - A linha "Poupança" da planilha não é mais usada.
  - A Prestação é uma conta normal (entra no Realizado). O Fundo de Reserva vem de outra conta corrente (transferência entre contas de Ativo).
  - O exercício é o conjunto dos ciclos do ano, não o ano civil.
  - Compras parceladas: despesa lançada por parcela, no pagamento da fatura (a conferência vem antes e só corrige o previsto); diferença de centavos na primeira parcela.
  - O app começa do zero: a planilha 2027 não é importada.
  - Tudo o que é do cartão (compras avulsas de `Crédito`, parcelas e assinaturas) entra no razão no pagamento da fatura. O saldo disponível no envelope de Crédito vem do planejamento e cai a cada compra lançada; as compras do ciclo atual consomem o envelope da fatura aberta (ciclo seguinte).
  - Contas iniciais: conta corrente Bradesco, um cartão e a conta Fundo de Reserva.
  - Ciclos contíguos, sem sobreposição; todo lançamento tem data.
