# Especificação de Sistema: Controle Financeiro Familiar (Visão de Planilha com Seções Configuráveis)

Quero desenvolver uma aplicação completa de finanças pessoais/familiares baseada na minha planilha atual e no meu fluxo operacional. A estrutura (seções, contas, ciclos) é **configurável por exercício**, e a segurança dos saldos vem de regras explícitas, não de um plano de contas contábil. *(Decisão de 2026-12-02: o sistema não usa partidas dobradas; ver seção 5.)*

---

## 1. Arquitetura e Stack Tecnológica

- **Linguagem base:** Rust (workspace organizado com um crate `core` compartilhado contendo toda a lógica de domínio, cálculos de ciclos/orçamentos e parser de faturas).
- **Plataformas:** WebApp (acesso via browser, no computador e no celular), com a interface também em Rust usando **egui/eframe**, compilada para WebAssembly. Não haverá versão Android nem iOS (mudado em 2026-12-30, seção 5). O build desktop existe só para desenvolvimento. Sem Tauri, Electron ou webview.
- **Backend / Banco de Dados / Auth:** **Supabase**, consumido exclusivamente via API (Auth, PostgREST e **funções RPC em PostgreSQL** para garantir atomicidade ACID nas operações que mexem em mais de um registro, como transferências e pagamento de fatura). As regras de negócio ficam no Rust; o banco grava de forma atômica e recusa dados que violem as regras de segurança da seção 2.
- **Conectividade:** Apenas online (não há requisito de modo offline/sincronização local).
- **Precisão numérica:** Toda aritmética financeira usa centavos inteiros no Rust e `NUMERIC(14,2)` no PostgreSQL. Nunca usar ponto flutuante (`f64`). Só reais (BRL) por enquanto.
- **Multi-usuário familiar:** Vários membros da família terão login próprio (Supabase Auth) acessando a mesma base familiar (entidade `Household` / `Family`), protegida por **Row Level Security (RLS)** no Supabase, com auditoria de quem criou/alterou cada lançamento.

---

## 2. Modelo de Dados (sem plano de contas contábil)

### 2.1 Peças do modelo
- **Contas de dinheiro:** só os lugares onde o dinheiro está de verdade, para conferir com o banco: contas correntes e cartões de crédito (cada cartão com seus dias de fechamento e vencimento). No início: conta corrente **Bradesco**, **um cartão** e a conta **Fundo de Reserva** (outra conta corrente, sem controle de extrato), de onde vêm os resgates.
- **Seções:** cada bloco da planilha (Principal, Dia-a-Dia Débito, Dia-a-Dia Crédito, Despesas Parceladas, Combustível…) é uma seção configurável. O comportamento de cada seção vem de atributos (seção 2.2), não de código fixo.
- **Lançamentos:** ciclo, seção, data, descrição, valor previsto, valor realizado, executado (sim/não), conta de dinheiro, fatura (quando é do cartão) e parcela `n/m` (quando parcelado).
- **Transferências:** movimento entre duas contas de dinheiro próprias (ex.: resgate do Fundo de Reserva para a conta corrente). É **um único registro com origem e destino**, nunca dois lançamentos soltos; não conta como receita nem despesa.
- **Ciclos e faturas:** como nas seções 3.1 e 3.3.
- **Lançamentos recorrentes** (chamados de modelos até 2026-12-06): itens que se repetem a cada ciclo (salário, contas fixas, assinaturas) e geram um lançamento previsto por ciclo, editável naquele ciclo.

### 2.2 Atributos de uma seção (lista fechada)
Os atributos são opções que o sistema conhece e testa; não existem fórmulas livres.

| Atributo | Opções |
|---|---|
| Nome e ordem de exibição | texto, número |
| Forma de exibição | itens linha a linha no Principal, ou sub-planilha que aparece no Principal só pelo total |
| Direção | entradas, saídas ou ambas |
| Meio | conta de dinheiro (qual) ou cartão (qual) |
| Efetivação (quando entra no saldo) | ao marcar `Executado`; imediata ao lançar; ou no pagamento da fatura (meio cartão) |
| Controle de saldo (orçamento) | não; ou sim, com orçamento padrão por ciclo e reserva $\max(0,\ \text{Orçamento} - \text{Gasto})$ no Principal |
| Parcelamento | permite ou não compras parceladas `n/m` |

Configuração da planilha atual, como exemplo:

| Seção | Exibição | Meio | Efetivação | Controle de saldo | Parcelamento |
|---|---|---|---|---|---|
| Principal | linha a linha | conta corrente | ao marcar Executado | não | não |
| Gastos Dia-a-Dia - Débito | sub-planilha | conta corrente | imediata | sim | não |
| Gastos Dia-a-Dia - Crédito | sub-planilha | cartão | pagamento da fatura | sim | não |
| Gastos Cartão - Despesas Parceladas | sub-planilha | cartão | pagamento da fatura | não | sim |
| Gastos Combustível | sub-planilha | conta corrente | imediata | sim | não |

### 2.3 Configuração por exercício
- O **exercício é o conjunto dos ciclos do ano**, não o ano civil: o exercício 2027 começa no primeiro ciclo (24-Dez-2026) e termina no último. Um lançamento de 26-Dez-2026 pertence ao exercício 2027.
- **Todas as seções, contas de dinheiro, ciclos e lançamentos recorrentes são configurados antes do início da operação** do exercício. Sem configuração completa, o exercício não começa.
- Durante o exercício a configuração fica **congelada**: o comportamento das seções não muda no meio do ano. Os valores do dia a dia continuam editáveis (previsto de um item, orçamento de uma seção num ciclo, itens que entram e saem de um ciclo).
- O dono pode **reabrir** o exercício para ajustes até o fim do seu último ciclo (decisão de 2026-12-05, seção 5). Ajustar nunca reescreve o que já foi lançado.
- A configuração **pode ser ajustada anualmente**: o exercício seguinte nasce de uma cópia da configuração anterior, que pode ser alterada antes de começar. Mudar a configuração nunca reescreve exercícios passados.

### 2.4 Regras de segurança dos saldos
1. **Saldo sempre calculado:** saldo de uma conta = saldo inicial + movimentos efetivados. Nenhum saldo é digitado, exceto o saldo inicial do exercício.
2. **Transferência atômica:** origem e destino gravados juntos, com origem diferente do destino; o dinheiro não some nem aparece.
3. **Planejado separado do realizado:** valores previstos, orçamentos e parcelas futuras não afetam o saldo das contas até serem efetivados.
4. **Fechamento de ciclo:** o ciclo só fecha quando o saldo calculado da conta corrente bate com o saldo real do banco informado pelo usuário, ou quando a diferença é registrada como um **ajuste explícito**. As compras no cartão do ciclo precisam estar pagas antes (decisão de 2026-12-29): depois de fechado, a fatura não poderia mais ser paga. Ciclo fechado não aceita alterações.
5. **Auditoria:** toda alteração guarda quem, quando e o valor anterior.

---

## 3. Regras de Negócio e Operacionalização (Mapeamento da Planilha)

### 3.1 Ciclos Personalizados (em vez de meses-calendário fixos)
- O controle anual é dividido em **ciclos customizáveis** (ex.: `24/Dez a 27/Jan`, `28/Jan a 24/Fev`, `25/Fev a 26/Mar`), alinhados ao recebimento do salário, fechamento de faturas e gastos de combustível.
- Os ciclos de um exercício são **contíguos e não se sobrepõem**: cada dia pertence a exatamente um ciclo. (A planilha 2027 tem falhas nisso, por exemplo 28-Jul fora de qualquer aba e 27–28-Ago em duas; o sistema não deve permitir.)
- **Todo lançamento pertence ao ciclo em que foi incluído**; a data é só informativa e pode ser qualquer dia (decisão de 2026-12-06, seção 5). (A planilha não registra datas, só o ciclo.)
- O saldo inicial do primeiro ciclo é informado manualmente para bater com o saldo bancário real. Nos ciclos seguintes, o **Saldo Transferido do Ciclo Anterior** é calculado automaticamente a partir do fechamento do ciclo anterior. O saldo passa inteiro: a antiga linha "Poupança" da planilha (que separava a sobra do mês) não é mais usada e não entra no sistema.

### 3.2 Estrutura da Visão "Planilha" por Ciclo
O sistema **precisa oferecer uma visão operacional equivalente à minha planilha atual**, montada a partir das seções configuradas (seção 2.2). Com a configuração atual, cada ciclo tem estes blocos:

1. **Principal (Lançamentos Mensais / Recorrentes):**
   - Receitas (salários, aposentadoria, pró-labore), transferências de entrada (ex.: resgate do Fundo de Reserva) e despesas fixas/recorrentes (prestação, luz, água, escola, diaristas, etc.).
   - Cada item tem: `Descrição`, `Executado (check true/false)`, `Entrada/Saída Prevista` e `Entrada/Saída Realizada`.
   - **Fluxo de ajuste:** Itens variáveis (ex.: Luz) nascem com valor estimado (ex.: R$ 400). Quando a conta chega (ex.: R$ 342), atualizo o previsto para R$ 342 e, ao pagar, marco como `Executado` (efetivando o movimento na conta bancária). Isso garante que o saldo previsto e o realizado convirjam para o saldo bancário real na virada do ciclo.
   - O **Realizado não é digitado à parte**: é o valor efetivado ao marcar `Executado` (na planilha, `Realizado = se(Executado; Previsto)`).
   - Os itens mudam de um ciclo para outro (entram e saem linhas). Itens recorrentes vêm de **lançamentos recorrentes** que geram uma instância por ciclo, editável naquele ciclo.
   - Todos os itens efetivados entram no Realizado, inclusive a Prestação (na planilha as linhas da Prestação e do Fundo de Reserva não tinham a fórmula do Realizado, o que era um erro). O resgate do Fundo de Reserva é uma transferência da conta Fundo de Reserva para a conta corrente.

2. **Seções com controle de saldo (orçamento):**
   - `Gastos Dia-a-Dia - Débito` (gastos no débito/Pix dentro do ciclo atual).
   - `Gastos Dia-a-Dia - Crédito` (gastos avulsos no crédito que cairão na fatura daquele ciclo).
   - `Gastos Combustível` (abastecimentos no ciclo).
   - **Regra do Saldo do Orçamento:** Cada seção com controle de saldo tem um teto (`Orçamento`) e a lista de gastos lançados no dia a dia. Na tabela Principal, aparecem duas linhas para cada uma:
     - O **Total Gasto** até o momento.
     - O **Saldo Restante do Orçamento**, calculado como $\max(0,\ \text{Orçamento} - \text{Total Gasto})$.
   - Se o gasto ultrapassar o orçamento, o saldo da seção pode aparecer negativo dentro da sub-planilha (como alerta visual), mas na tabela Principal o saldo restante nunca fica negativo (trava em zero) — logo, o fluxo de caixa previsto sempre reserva $\max(\text{Orçamento},\ \text{Total Gasto})$.
   - O orçamento de uma seção pode ser ajustado dentro de um ciclo.
   - Gastos de efetivação imediata (`Débito`, `Combustível`) entram no saldo da conta quando lançados (não há check `Executado`): o dinheiro já saiu. Gastos no cartão (`Crédito`) reduzem o saldo do orçamento na hora e entram no saldo da conta só no pagamento da fatura.
   - **Orçamento de Crédito da fatura aberta:** a seção `Crédito` de um ciclo reúne as compras da fatura paga naquele ciclo, feitas no ciclo anterior. Durante o ciclo atual, as compras no crédito consomem o orçamento do **ciclo seguinte** (o da fatura aberta), e o app mostra quanto resta nele. Mover uma compra para a fatura seguinte move o valor para o orçamento seguinte.

3. **Gastos Cartão - Despesas Parceladas e Assinaturas:**
   - Reúne compras parceladas (ex.: `Palermo - 6/10`) e assinaturas recorrentes no cartão (ex.: `Amazon Prime`, `Meli+`).
   - **Não possui controle de saldo**; soma diretamente no total previsto/realizado da fatura do cartão na tabela Principal.
   - **Parcelamento automático:** Ao cadastrar uma compra parcelada (ex.: R$ 700,00 em 10x), o sistema deve gerar automaticamente as 10 parcelas futuras nos ciclos correspondentes, identificando `1/10`, `2/10`, ..., `10/10`. A diferença de centavos fica na primeira parcela.
   - Cada parcela (e cada assinatura) é efetivada **no pagamento da fatura**, quando o valor sai da conta bancária. A conferência da fatura vem antes e só corrige os valores previstos. O total da compra e as parcelas futuras ficam no planejamento.
   - Assinaturas (ex.: `Amazon Prime`) são lançamentos recorrentes no cartão, sem número de parcelas.

### 3.3 Ciclo de Vida do Cartão de Crédito e Conciliação de Fatura
- Compras no cartão feitas durante o ciclo atual entram no **Previsto** da fatura do ciclo de destino (normalmente o próximo ciclo), tanto em `Gastos Dia-a-Dia - Crédito` quanto em `Despesas Parceladas`.
- **Virada de corte (fechamento):** Se uma compra feita perto do fechamento não entrar na fatura do ciclo esperado, o usuário deve conseguir **mover facilmente esse lançamento para a fatura seguinte**. Mover muda a fatura (e o orçamento) à qual o item pertence; a data da compra não muda. Cada cartão tem suas faturas (fechamento, vencimento, valor), separadas dos ciclos.
- **Pagamento da fatura:** efetiva de uma vez, numa operação atômica, todos os itens da fatura (compras avulsas, parcelas e assinaturas) e o débito do valor pago na conta corrente.
- **Conciliação com PDF da Fatura:**
  - Fase inicial: conciliação manual (marcar itens conferidos com a fatura, ajustar diferenças, mover itens não faturados para o próximo ciclo e, ao pagar a fatura, efetivar o pagamento no Realizado).
  - Evolução prevista desde a arquitetura: **importação do PDF da fatura do cartão**, extração dos lançamentos e tentativa de **conciliação automática** (matching por valor/data/descrição) com os itens lançados no sistema, **sempre exigindo revisão e aprovação explícita ("OK") do usuário** antes de efetivar.

### 3.4 Relatórios
- Os relatórios agrupam as seções (e seus itens) em **entradas e saídas**, por ciclo e por exercício. Não há balancete, DRE formal nem plano de contas.

---

## 4. O que espero de você agora (Claude Code)

Antes de sair escrevendo código, quero que você:
1. Analise a planilha anexada (se disponível) e esta especificação, apontando qualquer lacuna ou risco de modelagem.
2. Proponha a **arquitetura detalhada do repositório** (workspace Rust, estrutura do frontend egui para Web, e estrutura de migrations/RPCs no Supabase).
3. Desenhe o **Schema do Banco de Dados (PostgreSQL/Supabase)** cobrindo: famílias/usuários (RLS), configuração por exercício (seções, contas de dinheiro, ciclos, lançamentos recorrentes), lançamentos, transferências, orçamentos, parcelamentos e conciliação de faturas.
4. Sugira um **plano de implementação em fases (MVP → completo)** para executarmos passo a passo.

Fique à vontade para fazer perguntas técnicas antes de começarmos a Fase 1.

---

## 5. Decisões registradas

- 2026-12-02:
  - Interface em egui/eframe (web e Android), não Tauri v2. Sem versão iOS. (Android mudado em 2026-12-30, abaixo.)
  - Apenas online, como na seção 1.
  - A linha "Poupança" da planilha não é mais usada.
  - A Prestação é um item normal (entra no Realizado). O Fundo de Reserva vem de outra conta corrente (transferência entre contas de dinheiro).
  - O exercício é o conjunto dos ciclos do ano, não o ano civil.
  - Compras parceladas: efetivadas por parcela, no pagamento da fatura (a conferência vem antes e só corrige o previsto); diferença de centavos na primeira parcela.
  - O app começa do zero: a planilha 2027 não é importada.
  - Tudo o que é do cartão (compras avulsas de `Crédito`, parcelas e assinaturas) é efetivado no pagamento da fatura. O saldo disponível no orçamento de Crédito vem do planejamento e cai a cada compra lançada; as compras do ciclo atual consomem o orçamento da fatura aberta (ciclo seguinte).
  - Contas iniciais: conta corrente Bradesco, um cartão e a conta Fundo de Reserva.
  - Ciclos contíguos, sem sobreposição; todo lançamento tem data (só informativa desde 2026-12-06).
  - **Sem partidas dobradas:** o sistema não usa plano de contas, contas contábeis, razão, balancete nem DRE formal. No lugar: contas de dinheiro, seções configuráveis, lançamentos, transferências atômicas e as regras de segurança da seção 2.4. Isto substitui o pedido de partidas dobradas do `original.txt`.
  - **Seções configuráveis:** todas as seções (com contas de dinheiro, ciclos e lançamentos recorrentes) são configuradas antes do início da operação do exercício, ficam congeladas durante o exercício e podem ser ajustadas anualmente, sem alterar exercícios passados.
- 2026-12-04 (virada do exercício):
  - Uma compra no cartão pertence ao exercício em que é paga. Uma compra feita no fim do exercício N e paga numa fatura do N+1 é lançada no N+1, com a data da compra (anterior ao primeiro ciclo do N+1).
  - As parcelas de uma compra parcelada que caem depois do fim do N passam automaticamente para o N+1 quando ele começa.
  - O saldo inicial das contas do N+1 é sempre o saldo final calculado do N, sem digitação. Por isso o N+1 só começa com todos os ciclos do N fechados (e as faturas do N pagas).
- 2026-12-04 (membros da família):
  - O dono convida por e-mail. Quem entra com esse e-mail, confirmado, vê o convite e aceita. O app tem "Criar conta" na tela de entrada.
  - Membros fazem o dia a dia: lançamentos, transferências, orçamentos, faturas, parcelamentos e itens recorrentes. Só o dono configura os exercícios (criar, copiar, ciclos, iniciar; contas, seções e lançamentos recorrentes), fecha ciclos e cuida dos membros (convidar, cancelar convite, remover).
  - Quem criou e quem alterou por último cada lançamento aparece ao passar o mouse sobre a linha.
- 2026-12-05 (reabrir o exercício):
  - O dono pode reabrir um exercício em operação para ajustar a configuração até o fim do último ciclo dele, inclusive antes do primeiro ciclo começar (o exercício 2027 pode ser ajustado em dezembro de 2026). Na primeira versão desta decisão, só durante o ano civil do rótulo; mudado no mesmo dia pelo dono.
  - Enquanto está reaberto, ninguém lança (lançamentos, transferências, orçamentos, faturas). O dono retoma a operação, e a configuração é validada de novo, como no início.
  - Só muda o que não reescreve o passado: contas e seções que já têm lançamentos (ou orçamentos, parcelamentos, faturas, transferências, ajustes, ciclos fechados) só mudam de nome, e as seções também de ordem e exibição; elas não são removidas (o saldo inicial digitado de uma conta também muda enquanto o primeiro ciclo está aberto: mudado em 2026-12-10, abaixo). Os ciclos existentes ficam como estão; novos ciclos só depois do último (mudado em 2026-12-06, abaixo). Lançamentos recorrentes, contas e seções novas, e o que ainda não foi usado mudam à vontade.
- 2026-12-06 (datas dos ciclos no exercício reaberto):
  - Com o exercício reaberto, o dono muda as datas de início e fim dos ciclos ainda abertos. Cada ciclo continua o mesmo (o orçamento definido para ele fica com ele, e os lançamentos também, pela decisão abaixo).
  - Ciclo fechado não muda. O exercício começa no mesmo dia; os ciclos continuam contíguos, nenhum é removido e os novos vão depois do último. Na primeira versão desta decisão o exercício também não terminava antes, porque o lançamento seguia a data; mudado no mesmo dia pelo dono (abaixo).
- 2026-12-06 (lançamentos presos ao ciclo):
  - Lançamentos, transferências, ajustes e faturas pertencem ao ciclo em que o usuário os inclui, não ao ciclo em que a data cai. A data é só informativa e pode ser qualquer dia, até fora do exercício. Uma compra no cartão que está numa fatura fica no ciclo da fatura.
  - O lançamento pode mudar de ciclo, entre ciclos abertos. Mover uma compra para a próxima fatura a leva para o ciclo dessa fatura.
  - A fatura tem ciclo próprio, escolhido ao abri-la (o padrão é o ciclo do vencimento); um cartão tem uma fatura por ciclo. As parcelas de uma compra parcelada vão uma por ciclo a partir do ciclo da primeira, todas com a data da compra.
  - O saldo de um ciclo soma os registros efetivados dele e dos anteriores. Ciclo fechado trava os registros que estão nele.
  - Com o exercício reaberto, ele pode terminar antes: nenhum registro fica fora dos seus ciclos.
- 2026-12-06 (nome dos recorrentes):
  - Os "modelos recorrentes" passam a se chamar **lançamentos recorrentes**: o nome que aparece na configuração e no botão que os gera no ciclo. O comportamento não muda.
- 2026-12-07 (comunicar a situação dos orçamentos):
  - Em Orçamentos, no início da página, o usuário escolhe um ciclo numa lista, marca as seções com orçamento que quer informar e clica em **Comunicar Situação**: o botão copia para a área de transferência um texto com o orçamento, o gasto e o restante de cada seção marcada. As seções de cartão aparecem no ciclo seguinte (a fatura aberta, que recebe as compras de hoje); as outras, no ciclo escolhido. O usuário cola o texto onde quiser; o app não envia mensagem sozinho (mudado em 2026-12-10: antes abria o programa de e-mail).
- 2026-12-10 (corrigir o saldo inicial):
  - Com o exercício reaberto e o primeiro ciclo ainda aberto, o dono corrige o saldo inicial de uma conta mesmo que ela já tenha movimentos. Nenhum lançamento muda: o saldo é calculado, então o previsto e o realizado de todos os ciclos se acertam.
  - Depois que o primeiro ciclo fecha, o saldo inicial trava de novo: o fechamento já conferiu o saldo com o banco, e uma diferença daí em diante é um ajuste com motivo, no fechamento do ciclo.
  - A conta copiada do exercício anterior não muda o saldo inicial: ele é o saldo final calculado do anterior.
- 2026-12-30 (sem versão Android):
  - Não haverá versão Android: o app web ficou bom na tela do celular e é ele que se usa lá. Isto substitui as versões Android/iPhone pedidas no `original.txt`.
- 2026-12-30 (o Total do ciclo soma o saldo transferido):
  - Na tela Ciclo, a linha **Total** soma o **Saldo Transferido do Ciclo Anterior** nas entradas, previstas e realizadas, em todos os ciclos (no primeiro, o saldo que veio do exercício anterior). O **Saldo do ciclo** não muda: é o total das entradas menos o das saídas. Na planilha, o Total deixava esse saldo de fora.
