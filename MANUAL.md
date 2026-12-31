# Manual do Oeconomicae

Este manual explica como usar o Oeconomicae no dia a dia: da configuração do exercício aos
lançamentos, ao cartão de crédito e aos resultados. Os nomes de contas, seções e valores são
exemplos.

## Sumário

1. [Conceitos](#1-conceitos)
2. [Entrar e criar a família](#2-entrar-e-criar-a-família)
3. [Configurar o exercício](#3-configurar-o-exercício)
4. [O dia a dia no ciclo](#4-o-dia-a-dia-no-ciclo)
5. [Cartão de crédito](#5-cartão-de-crédito)
6. [Fechar o ciclo](#6-fechar-o-ciclo)
7. [Resultados](#7-resultados)
8. [Virada do exercício](#8-virada-do-exercício)
9. [Preferências e saúde do app](#9-preferências-e-saúde-do-app)
10. [Quem pode fazer o quê](#10-quem-pode-fazer-o-quê)
11. [Dicas e formatos](#11-dicas-e-formatos)

## 1. Conceitos

| Conceito | O que é |
|---|---|
| **Família** | o grupo que divide as finanças. Tem um dono e membros convidados por e-mail. |
| **Exercício** | o ano de controle, formado pelos ciclos dele (não é o ano civil). O exercício 2027 pode começar em 24/12/2026. |
| **Ciclo** | o período de controle, com início e fim livres (por exemplo, de um salário ao outro). Os ciclos são contíguos: cada dia pertence a um só ciclo. |
| **Conta** | onde o dinheiro está: conta corrente (inclui reservas e investimentos) ou cartão de crédito. |
| **Seção** | um bloco da planilha (Principal, Gastos Débito, Gastos Crédito, Parceladas, Combustível...). O comportamento vem dos atributos dela, não do nome. |
| **Lançamento** | um item de uma seção num ciclo: data, descrição, previsto e realizado. |
| **Lançamento recorrente** | um item que se repete todo ciclo (salário, luz, escola) e é gerado com um clique. |
| **Transferência** | dinheiro entre duas contas suas. É um só registro, com origem e destino. Não é receita nem despesa. |
| **Orçamento** | o teto de gasto de uma seção num ciclo. |
| **Fatura** | o que um cartão cobra num ciclo. O pagamento dela efetiva tudo o que está nela de uma vez. |

Três regras valem em todo o app:

- **O saldo é sempre calculado**: saldo inicial + o que foi efetivado. Ninguém digita saldo, a não
  ser o saldo inicial do primeiro exercício.
- **O previsto não mexe no saldo.** Valores previstos, orçamentos, parcelas futuras e compras no
  cartão ainda não pagas ficam só no planejamento.
- **O lançamento pertence ao ciclo em que foi incluído.** A data é só informativa.

```mermaid
flowchart LR
    A[Lançamento previsto] -->|marcar Executado,<br/>lançar no débito<br/>ou pagar a fatura| B[Lançamento efetivado]
    B --> C[Saldo da conta]
    A -. não altera .-> C
```

## 2. Entrar e criar a família

1. Na tela de entrada, use **Criar conta** com seu e-mail e uma senha. Confirme o e-mail pelo link
   recebido e depois use **Entrar**. Para colar a senha no celular, mantenha o dedo no campo e
   toque em **Colar** (vale para qualquer campo de texto do app). Se o navegador perguntar,
   permita o acesso à área de transferência.
2. Quem ainda não faz parte de uma família vai direto para **Configurações**:
   - para começar a sua, informe o **Nome da família** e clique em **Criar família**. Você será o
     dono;
   - se alguém convidou você, o convite aparece em **Convites**: clique em **Aceitar**.
3. O dono convida os demais em **Configurações → Família**, com **Convidar por e-mail**. A
   pessoa cria a conta com esse mesmo e-mail, confirma e aceita o convite.

```mermaid
sequenceDiagram
    actor Dono
    actor Membro
    participant App
    Dono->>App: Convidar por e-mail
    Membro->>App: Criar conta (mesmo e-mail)
    Membro->>Membro: Confirma o e-mail
    Membro->>App: Entrar
    App-->>Membro: Mostra o convite
    Membro->>App: Aceitar
    App-->>Dono: Membro aparece na Família
```

O dono pode **Cancelar convite** e **Remover** membros.

## 3. Configurar o exercício

Tudo é configurado **antes** de o exercício começar. Depois de iniciado, a configuração fica
congelada, para que o comportamento das seções não mude no meio do ano. Só o dono configura.

```mermaid
flowchart TD
    A[Novo exercício: Ano + Criar exercício] --> B[Contas e saldos iniciais]
    B --> C[Seções e seus atributos]
    C --> D[Ciclos]
    D --> E[Lançamentos recorrentes]
    E --> F{Configuração completa?}
    F -- não --> B
    F -- sim --> G[Iniciar exercício]
    G --> H[Exercício em operação]
```

### 3.1 Contas

Em **Nova conta**, escolha o **Tipo**:

- **Conta corrente**: informe o **Saldo inicial (R$)**, igual ao saldo do banco no primeiro dia
  do exercício. Reservas (por exemplo, um fundo de reserva) também são contas correntes.
- **Cartão de crédito**: informe o **Dia de fechamento**, o **Dia de vencimento** e a conta que
  paga a fatura (**Pago pela conta**).

### 3.2 Seções

Cada seção é um bloco da visão do ciclo. Em **Nova seção**, defina:

| Atributo | Opções |
|---|---|
| Nome e Ordem | como aparece e em que posição |
| Exibição | **linha a linha no Principal** ou **sub-planilha** (só o total aparece no Principal) |
| Direção | entradas, saídas, ou entradas e saídas |
| Meio | a conta movimentada (conta corrente ou cartão) |
| Efetivação | **ao marcar Executado**, **imediata ao lançar** ou **no pagamento da fatura** (cartão) |
| Controle de saldo | sem orçamento, ou com um orçamento padrão por ciclo |
| Parcelamento | se aceita compras parceladas |

Um exemplo de configuração que reproduz a planilha:

| Seção | Exibição | Meio | Efetivação | Orçamento | Parcelamento |
|---|---|---|---|---|---|
| Principal | linha a linha | conta corrente | ao marcar Executado | não | não |
| Gastos Dia-a-Dia - Débito | sub-planilha | conta corrente | imediata | sim | não |
| Gastos Dia-a-Dia - Crédito | sub-planilha | cartão | pagamento da fatura | sim | não |
| Despesas Parceladas e Assinaturas | sub-planilha | cartão | pagamento da fatura | não | sim |
| Gastos Combustível | sub-planilha | conta corrente | imediata | sim | não |

### 3.3 Ciclos

Em **Editar ciclos**, informe o início e o fim de cada ciclo e use **Adicionar ciclo** para o
próximo. Termine com **Salvar ciclos**. O app recusa ciclos com buracos ou sobreposição.

### 3.4 Lançamentos recorrentes

Em **Novo lançamento recorrente**, escolha a **Seção**, a **Descrição**, o **Movimento** (entrada
ou saída) e o **Valor estimado (R$)**. Exemplos: salário, prestação, luz, escola e assinaturas no
cartão.

### 3.5 Iniciar e ajustar

- **Iniciar exercício** confere a configuração e libera os lançamentos.
- **Reabrir para ajustes** (só o dono, até o fim do último ciclo) permite mudar o que ainda não
  foi usado. Também permite mudar as datas dos ciclos ainda abertos e acrescentar ciclos no fim.
  Enquanto o exercício está reaberto, ninguém lança. Depois, use **Retomar operação**.
- O que já tem lançamentos só muda de nome (e, nas seções, de ordem e de exibição). Nada é
  apagado.
- A exceção é o **saldo inicial** de uma conta: enquanto o primeiro ciclo estiver aberto, ele
  pode ser corrigido mesmo com lançamentos, e o previsto e o realizado de todos os ciclos se
  acertam. Depois que o primeiro ciclo fecha, uma diferença vira ajuste no **Fechar ciclo**. A
  conta copiada do exercício anterior não muda: o saldo inicial dela é o saldo final do anterior.

## 4. O dia a dia no ciclo

### 4.1 A tela Ciclo

É a tela principal e equivale a uma aba da planilha. No topo fica a escolha do **Ciclo**. Abaixo
aparecem:

- o **Saldo transferido do ciclo anterior**;
- o **Principal**, com Executado, Entrada/Saída prevista e Entrada/Saída realizada;
- o total gasto e o que resta do orçamento de cada sub-planilha;
- as transferências e os ajustes de fechamento;
- o **Total** das entradas e saídas do ciclo, com o saldo transferido somado nas entradas;
- o **Saldo do ciclo**: o total das entradas menos o das saídas.

```mermaid
flowchart TD
    S[Início do ciclo] --> R[Gerar lançamentos recorrentes]
    R --> P[Ajustar o previsto de cada item<br/>quando a conta chega]
    P --> X[Marcar Executado ao pagar]
    S --> D[Lançar gastos do dia a dia<br/>Débito, Crédito, Combustível]
    S --> T[Nova transferência entre contas]
    X --> F[Fechar ciclo]
    D --> F
    T --> F
```

No celular (telas com menos de 600 dp de largura), o ciclo aparece em lista, em vez de tabela. Cada
linha mostra a descrição, a situação (previsto, executado ou realizado) e o valor, com as saídas em
negativo. Toque na linha para ver o previsto, o realizado e quem lançou, e para **Editar** ou
**Remover**. As telas **Ciclo**, **Lançar** e **Cartão** ficam na barra de baixo; as outras, e o
botão **Sair**, ficam em **Mais**.

**Imprimir**, no topo, abre a lista dos ciclos do exercício, todos marcados. Desmarque os que não
quer (**Desmarcar todos** ajuda a imprimir um só) e clique em **Imprimir**: o app baixa um PDF com
uma capa (o nome da família, os e-mails dos integrantes e a data e a hora da impressão) e um ciclo
por página (ou mais, se for comprido), com as mesmas linhas da tela, da conta escolhida, e os
gastos de cada sub-planilha. Para deixar esses gastos de fora, desmarque **Imprimir as
sub-planilhas de cada ciclo**; os totais delas continuam na tabela. **Cancelar** fecha a lista sem
imprimir.

### 4.2 Principal

1. No início do ciclo, clique em **Gerar lançamentos recorrentes**. Os itens fixos entram com o
   valor estimado.
2. Para um item avulso, use **Novo item no Principal**. A data já vem com o dia de hoje. Depois de
   **Salvar item**, o formulário do próximo item abre com o cursor na Descrição.
3. Quando a conta chega com outro valor (a luz estimada em R$ 400,00 veio R$ 342,00), use
   **Editar** e corrija o previsto.
4. Ao pagar, marque **Executado**. O valor passa para o realizado e entra no saldo da conta.

### 4.3 Sub-planilhas (gastos com orçamento)

Abra a sub-planilha da seção no Ciclo. A linha de novo item já vem com a data de hoje e o cursor
no campo de data. Preencha a descrição e o valor e clique em **Lançar**. O cursor volta para a
data, pronto para o próximo gasto.

- Débito e Combustível (efetivação imediata) entram no saldo na hora: o dinheiro já saiu.
- Crédito reduz o orçamento na hora, mas só entra no saldo quando a fatura é paga.
- **Ajustar orçamento deste ciclo** muda o teto só deste ciclo.
- Se o gasto passar do orçamento, a sub-planilha mostra o saldo negativo. No Principal, o que
  resta fica em zero.

### 4.4 Lançar (atalho para o celular)

A tela **Lançar** é o caminho rápido para registrar um gasto na rua. Informe a **Seção**, o
**Valor (R$)**, a **Descrição** e a **Data** (hoje, por padrão) e clique em **Lançar**. A tela
mostra quanto resta do orçamento e lista os lançamentos da seção no ciclo, os mais recentes
primeiro.

Uma compra no crédito durante o ciclo atual consome o orçamento da **fatura aberta**, que é a do
ciclo seguinte. A tela mostra quanto resta nele.

Em qualquer tela, enquanto o app salva ou carrega os dados, aparece um aviso ("Salvando...",
"Carregando...") e a tela fica travada até a resposta chegar. Se o servidor não responder em 30
segundos, a tela destrava e mostra o erro. Confira se o lançamento apareceu antes de repetir.

### 4.5 Transferências

Em **Nova transferência**, escolha as contas **De** e **Para**, a data e o valor, e clique em
**Transferir**. Um exemplo é o resgate do fundo de reserva para a conta corrente. O dinheiro sai
de uma conta e entra na outra no mesmo registro.

### 4.6 Quem lançou

Passe o mouse sobre um lançamento para ver quem o criou e quem o alterou por último.

## 5. Cartão de crédito

Tudo o que é do cartão (compras avulsas, parcelas e assinaturas) só sai da conta corrente quando
a fatura é paga.

```mermaid
stateDiagram-v2
    [*] --> Prevista: compras lançadas no ciclo da fatura
    Prevista --> Aberta: Abrir fatura (fechamento e vencimento)
    Aberta --> Aberta: Conferido / Corrigir valor
    Aberta --> Aberta: Mover para a próxima fatura / Excluir
    Aberta --> Paga: Pagar fatura
    Paga --> [*]: itens efetivados e valor debitado da conta
```

### 5.1 A tela Cartão

Escolha o cartão e o ciclo. A tela lista as compras e as parcelas que a fatura daquele ciclo paga.

- **Ordenar**: clique no título **Data**, **Descrição** ou **Valor**. Outro clique no mesmo título
  inverte a ordem; a seta mostra a coluna e o sentido.
- **Buscar**: digite parte da data (`05/01`, `5/1`, `01/2027`), da descrição (maiúsculas e acentos
  não importam) ou do valor (`150,01`). A tela mostra quantos itens encontrou e a soma deles. O
  **Total** e **Pagar fatura** continuam valendo para a fatura inteira.

1. **Abrir fatura**: confirma as datas de fechamento e de vencimento sugeridas.
2. **Conferir**: compare cada item com a fatura do banco e marque **Conferido**. Se o banco cobrou
   outro valor, use **Corrigir valor**.
3. **Mover para a próxima fatura**: use para a compra feita perto do fechamento que o banco só vai
   cobrar na próxima fatura. O item e o valor dele vão para o orçamento do ciclo seguinte. A data
   da compra não muda.
4. **Excluir**: apaga o lançamento, depois de confirmar. Numa compra parcelada, apaga só aquela
   parcela. Item de fatura paga não pode ser excluído.
5. **Pagar fatura (R$ ...)**: informe a data em **Pagar em**. O pagamento efetiva tudo de uma vez
   e debita o total da conta que paga o cartão.

No celular, os itens aparecem em lista. Marque a caixa ao lado do item para conferir e toque no item
para ver quem lançou e usar **Corrigir valor**, **Mover para a próxima fatura** ou **Excluir**.

### 5.2 Nova compra

**Nova compra** lança uma compra à vista na fatura escolhida no início da tela.

- Informe a **Descrição**, a **Data da compra** e o **Valor (R$)**, e clique em **Lançar compra**.
  Se o cartão tiver mais de uma seção, escolha também a **Seção**. Numa seção que aceita entradas e
  saídas, o **Tipo** pode ser **Compra** ou **Estorno**.
- A data começa em hoje e é só informativa: a compra entra na fatura escolhida, qualquer que seja
  a data.
- Se a fatura ainda não foi aberta, a compra aguarda e entra nela em **Abrir fatura**.
- Numa fatura já paga, o botão fica desligado.

### 5.3 Compra parcelada

**Nova compra parcelada** aparece quando o cartão tem uma seção com parcelamento ligado. Se houver
só uma seção assim, as parcelas vão direto para ela.

```mermaid
flowchart LR
    A[Nova compra parcelada<br/>Total R$ 700,00 em 3x] --> B[1/3: R$ 233,34<br/>ciclo da 1ª fatura]
    A --> C[2/3: R$ 233,33<br/>ciclo seguinte]
    A --> D[3/3: R$ 233,33<br/>mais um ciclo]
    B & C & D --> E[Cada parcela é efetivada<br/>no pagamento da sua fatura]
```

- Informe a **Descrição**, a **Data da compra**, o **Total (R$)** e o número de **Parcelas**
  (de 2 a 120), e clique em **Lançar parcelas**.
- A primeira parcela cai no ciclo escolhido na tela, e cada uma das seguintes cai num ciclo
  depois. A diferença de centavos fica na primeira parcela.
- As parcelas que passam do fim do exercício entram no exercício seguinte quando ele começa.

## 6. Fechar o ciclo

Fechar o ciclo confere o app com o banco. Depois de fechado, o ciclo não aceita mais alterações.
Só o dono fecha ciclos, e eles fecham em ordem: antes, os anteriores.

```mermaid
flowchart TD
    A[Fechar ciclo] --> B[Informar o Saldo do banco]
    B --> C{Bate com o saldo calculado?}
    C -- sim --> D[Ciclo fechado]
    C -- não --> E[Informar o Motivo da diferença]
    E --> F[Diferença registrada como ajuste]
    F --> D
    D --> G[O saldo passa para o próximo ciclo]
```

Antes de fechar, confira se os itens pagos estão marcados como Executado. Assim a diferença fica
pequena ou zera.

O ciclo só fecha com as compras no cartão pagas: enquanto houver uma compra não paga nele, a tela
diz qual cartão falta pagar no lugar do botão **Fechar ciclo**. Em **Cartão**, abra e pague a fatura
do ciclo, ou mova ou exclua os itens que não são dela.

## 7. Resultados

| Tela | O que mostra |
|---|---|
| **Ciclo** | o previsto e o realizado do ciclo e o saldo do ciclo |
| **Contas** | o saldo inicial e o saldo atual de cada conta. Escolha uma conta para ver os **Movimentos** de um ciclo ou do ano, com o saldo depois de cada um, para comparar com o extrato. |
| **Orçamentos** | cada seção com orçamento, ciclo a ciclo: orçamento, gasto e quanto resta |
| **Relatórios** | entradas e saídas por seção e por item, previsto e realizado, por ciclo e no exercício, e os saldos por conta ao fim de cada ciclo |

### 7.1 Comunicar a situação dos orçamentos

Em **Orçamentos**, no topo da página:

1. escolha o ciclo;
2. marque as seções que devem entrar no texto. As de cartão aparecem com "(próximo ciclo)", porque
   as compras de hoje vão para a fatura aberta;
3. clique em **Comunicar Situação**. O texto é copiado para a área de transferência. Cole onde
   quiser, por exemplo no grupo da família.

## 8. Virada do exercício

```mermaid
flowchart LR
    A[Exercício N em operação] --> B[Copiar para o próximo exercício]
    B --> C[Exercício N+1 em configuração<br/>contas, seções e recorrentes copiados]
    C --> D[Ajustar o que mudar no ano]
    A --> E[Fechar todos os ciclos do N<br/>e pagar as faturas]
    D & E --> F[Iniciar exercício N+1]
    F --> G[Saldos iniciais = saldos finais do N]
```

- **Copiar para o próximo exercício** cria o N+1 com as contas, as seções e os lançamentos
  recorrentes do N, para ajustar.
- Os saldos iniciais do N+1 são os saldos finais calculados do N. Ninguém digita esses valores.
  Por isso o N+1 só começa com todos os ciclos do N fechados.
- **Encerrar exercício** (só o dono, em **Configurações**) fica disponível quando todos os ciclos do
  exercício estão fechados. O app pede confirmação, porque não dá para desfazer: o exercício fica
  só para consulta e não reabre para ajustes. Encerrar o N não é necessário para iniciar o N+1, e
  pode ser feito antes ou depois.
- Uma compra feita no fim do N e paga numa fatura do N+1 é lançada no N+1, com a data da compra.

## 9. Preferências e saúde do app

Em **Preferências → Tela**, escolha o **Tema** (Claro ou Escuro) e o **Tamanho da fonte** (Pequena,
Normal, Média, Grande ou Muito grande). Essas escolhas ficam no seu perfil e valem em qualquer
aparelho.

A tela **Saúde** mostra se o app está funcionando bem. Ela também abre pelo botão **Saúde do app**
na tela de entrada, para quando não der para entrar.

- **Servidor**: se o site, o login e o banco de dados respondem, em quanto tempo e quantas
  verificações deram certo. *Lento* é uma resposta acima de 2 segundos. O banco de dados só é
  verificado depois de entrar.
- **Página e navegador**: quanto o app levou para abrir, o tamanho do download, a memória em uso, o
  tempo para desenhar a tela, a data da versão aberta e o navegador.

Com a tela aberta, o app verifica os servidores a cada 60 segundos; **Verificar agora** não espera.
As medidas são só deste aparelho e somem ao fechar ou recarregar o app.

### Backup do banco de dados

Depois de entrar, o fim da tela **Saúde** tem **Exportar backup (SQL)**. O botão baixa o arquivo
`oeconomicae-backup-AAAA-MM-DD-HHMM.sql` com a estrutura do banco e todos os dados da família, de
todos os exercícios, inclusive o histórico de alterações. O plano gratuito do Supabase não faz
backup: exporte de tempos em tempos e guarde o arquivo fora do computador.

- O arquivo não é protegido por senha. Guarde num lugar seguro.
- Se alguém da família alterar algo durante a exportação, o app avisa e nada é salvo; exporte de novo.
- **Para restaurar**, crie um projeto **novo e vazio** no Supabase e rode
  `psql "<connection string>" -v ON_ERROR_STOP=1 -f <arquivo>`, ou cole o conteúdo no SQL Editor se
  o arquivo for pequeno.
- As senhas não vão no backup. O começo do arquivo tem o comando que define uma senha nova para
  cada usuário depois de restaurar. Por fim, aponte o app para o projeto novo.

## 10. Quem pode fazer o quê

| Ação | Dono | Membro |
|---|---|---|
| Lançamentos, transferências, orçamentos, faturas, parcelamentos | sim | sim |
| Gerar lançamentos recorrentes do ciclo | sim | sim |
| Configurar exercícios (contas, seções, ciclos, recorrentes, iniciar, reabrir, encerrar, copiar) | sim | não |
| Fechar ciclos | sim | não |
| Convidar, cancelar convite, remover membros | sim | não |

## 11. Dicas e formatos

- **Valores**: `1.234,56` (também aceita `1234,56` ou `12.50`).
- **Datas**: `dd/mm/aaaa`. Pode digitar só os números: `10122026` vira `10/12/2026`.
- **O app é só online.** Sem internet não há como lançar. Nada fica guardado no aparelho além do
  login.
- **Tudo é auditado**: cada alteração guarda quem fez, quando e o valor anterior.
