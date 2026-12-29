//! Configurações: the household, its fiscal years, and the setup of a year before it starts
//! (cycles, money accounts, sections, recurring templates), then starting it and copying it to
//! the next year (`docs/sheets/gemini.md` §2.2, §2.3, §3.1). Read-only once the year operates.
//! Every change goes through `Session::dispatch`.

use oeconomicae_engine::{MemberRole, Session, Value, json};
use oeconomicae_model::{
    AccountId, AccountKind, Direction, FiscalYearBook, Flow, MoneyAccount, SectionDisplay,
    Settlement, YearState,
};
use oeconomicae_money::Money;

use crate::cycle::date_field;
use crate::format;
use crate::forms::{AccountDraft, SectionDraft, TemplateDraft, YearDraft};
use crate::theme::Tokens;

/// The Configurações screen's forms and its last error.
#[derive(Debug, Clone, Default)]
pub struct SettingsState {
    pub household_name: String,
    /// The e-mail typed to invite someone.
    pub invite_email: String,
    pub new_year: Option<YearDraft>,
    pub copy: Option<YearDraft>,
    pub cycles: Option<YearDraft>,
    pub account: Option<AccountDraft>,
    pub section: Option<SectionDraft>,
    pub template: Option<TemplateDraft>,
    /// Closing the year waits for a confirmation.
    pub closing: bool,
    pub error: Option<String>,
}

/// How an account's opening balance reads. One copied from the previous year, while this year
/// configures, is not typed: it opens with what its origin closed with (`amount`, once the
/// previous year is loaded).
pub fn opening_text(
    typed: Money,
    carried: bool,
    previous: Option<i32>,
    amount: Option<Money>,
) -> String {
    match (carried, previous, amount) {
        (false, _, _) => format!("saldo inicial R$ {}", format::amount(typed)),
        (true, Some(previous), Some(amount)) => format!(
            "saldo inicial R$ {}, o saldo final de {previous}",
            format::amount(amount)
        ),
        (true, _, _) => "saldo inicial: o saldo final do exercício anterior".to_string(),
    }
}

/// What starting `label` takes from `previous` (the year it was copied from), and whether it can
/// yet: `open_cycles` of `previous` are still open. `None` for a year not copied from another.
pub fn start_note(label: i32, previous: Option<i32>, open_cycles: Option<usize>) -> Option<String> {
    let previous = previous?;
    Some(match open_cycles {
        Some(0) => format!(
            "Ao iniciar, as contas copiadas de {previous} abrem com o saldo final de {previous}, \
             e as parcelas ainda a pagar de {previous} passam para {label}."
        ),
        Some(1) => format!(
            "{previous} ainda tem 1 ciclo aberto: feche-o antes de iniciar {label}, porque o \
             saldo inicial vem do fechamento de {previous}."
        ),
        Some(open) => format!(
            "{previous} ainda tem {open} ciclos abertos: feche-os antes de iniciar {label}, \
             porque o saldo inicial vem do fechamento de {previous}."
        ),
        None => format!("Carregando {previous}…"),
    })
}

/// What closing a year does or, with `open_cycles` still open, what it waits for.
pub fn close_note(open_cycles: usize) -> String {
    match open_cycles {
        0 => "Todos os ciclos estão fechados: o exercício já pode ser encerrado. Depois disso \
              ele fica só para consulta e não reabre."
            .to_string(),
        1 => "Para encerrar o exercício, feche o ciclo que ainda está aberto.".to_string(),
        open => {
            format!("Para encerrar o exercício, feche os {open} ciclos que ainda estão abertos.")
        }
    }
}

/// True when the account with id `id` (as text) opens with the previous year's closing.
fn carried(session: &Session, id: Option<&str>) -> bool {
    id.and_then(|id| id.parse().ok())
        .is_some_and(|id| session.is_carried(AccountId::new(id)))
}

impl SettingsState {
    /// A change was saved: the forms close.
    pub fn on_saved(&mut self) {
        *self = Self::default();
    }

    /// A change was refused by the server: the form stays open with the reason.
    pub fn on_failed(&mut self, reason: String) {
        self.error = Some(reason);
    }
}

/// Runs command `id` with `params` (or shows why the form cannot be sent).
fn send(session: &mut Session, state: &mut SettingsState, id: &str, params: Result<Value, String>) {
    let result = params.and_then(|params| {
        session
            .dispatch(id, &params)
            .map_err(|err| session.explain(&err))
    });
    state.error = result.err();
}

pub fn state_label(state: YearState) -> &'static str {
    match state {
        YearState::Configuring => "em configuração",
        YearState::Operating => "em operação",
        YearState::Reopened => "reaberto para ajustes",
        YearState::Closed => "encerrado",
    }
}

fn display_label(display: SectionDisplay) -> &'static str {
    match display {
        SectionDisplay::PrincipalRows => "linha a linha no Principal",
        SectionDisplay::Subsheet => "sub-planilha (total no Principal)",
    }
}

fn direction_label(direction: Direction) -> &'static str {
    match direction {
        Direction::In => "entradas",
        Direction::Out => "saídas",
        Direction::Both => "entradas e saídas",
    }
}

fn settlement_label(settlement: Settlement) -> &'static str {
    match settlement {
        Settlement::OnExecute => "ao marcar Executado",
        Settlement::Immediate => "imediata ao lançar",
        Settlement::OnStatementPayment => "no pagamento da fatura",
    }
}

fn flow_label(flow: Flow) -> &'static str {
    match flow {
        Flow::In => "entrada",
        Flow::Out => "saída",
    }
}

fn account_name(accounts: &[MoneyAccount], id: Option<&str>) -> String {
    id.and_then(|id| accounts.iter().find(|a| a.id.to_string() == id))
        .map_or_else(|| "(escolha)".to_string(), |a| a.name.clone())
}

pub fn show(ui: &mut egui::Ui, session: &mut Session, state: &mut SettingsState, tokens: Tokens) {
    let overview = session.overview();
    if !overview.supabase_connected {
        ui.colored_label(
            tokens.text_muted,
            "Entre com sua conta para configurar a família e os exercícios.",
        );
        // The demo household's year, to read: without a sign-in nobody owns it.
        if let Some(book) = session.fiscal_year().cloned() {
            ui.add_space(12.0);
            egui::ScrollArea::both().show(ui, |ui| {
                year(ui, session, state, tokens, &book);
            });
        }
        return;
    }
    if overview.saving {
        ui.colored_label(tokens.text_muted, "Salvando...");
    } else if overview.loading_year {
        ui.colored_label(tokens.text_muted, "Carregando...");
    }
    if let Some(error) = &state.error {
        ui.colored_label(tokens.status_offline, error);
    }
    ui.add_space(4.0);

    egui::ScrollArea::both().show(ui, |ui| {
        if !overview.has_household {
            household(ui, session, state, tokens);
            return;
        }
        family(ui, session, state, tokens);
        ui.add_space(12.0);
        years(ui, session, state, tokens);
        if let Some(book) = session.fiscal_year().cloned() {
            ui.add_space(12.0);
            year(ui, session, state, tokens, &book);
        }
    });
}

fn household(ui: &mut egui::Ui, session: &mut Session, state: &mut SettingsState, tokens: Tokens) {
    let invites = session.pending_invites().to_vec();
    if !invites.is_empty() {
        ui.heading("Convites");
        egui::Grid::new("pending_invites")
            .striped(true)
            .show(ui, |ui| {
                for invite in &invites {
                    ui.label(format!("Família “{}”", invite.household_name));
                    match &invite.invited_by {
                        Some(by) => ui.colored_label(tokens.text_muted, format!("convite de {by}")),
                        None => ui.label(""),
                    };
                    if ui.button("Aceitar").clicked() {
                        let id = invite.id.to_string();
                        send(session, state, "invite.accept", Ok(json!({"id": id})));
                    }
                    ui.end_row();
                }
            });
        ui.colored_label(
            tokens.text_muted,
            "Ao aceitar, você passa a ver e lançar no dia a dia dessa família.",
        );
        ui.add_space(12.0);
        ui.label("Ou crie a sua própria família.");
    } else {
        ui.label("Você ainda não faz parte de uma família. Crie a sua para começar.");
        ui.colored_label(
            tokens.text_muted,
            "Se alguém convidou você, o convite aparece aqui assim que seu e-mail estiver \
             confirmado.",
        );
    }
    ui.horizontal(|ui| {
        ui.label("Nome da família");
        ui.text_edit_singleline(&mut state.household_name);
        if ui.button("Criar família").clicked() {
            let name = state.household_name.clone();
            send(
                session,
                state,
                "household.create",
                Ok(json!({"name": name})),
            );
        }
    });
    ui.colored_label(tokens.text_muted, "Depois, crie o primeiro exercício.");
}

/// The household's members and pending invitations; the owner invites, withdraws and removes.
fn family(ui: &mut egui::Ui, session: &mut Session, state: &mut SettingsState, tokens: Tokens) {
    let Some(household) = session.household().cloned() else {
        return;
    };
    let owner = session.is_owner();
    let me = session.overview().user_email;
    egui::CollapsingHeader::new(format!("Família “{}”", household.name))
        .default_open(false)
        .show(ui, |ui| {
            egui::Grid::new("members").striped(true).show(ui, |ui| {
                for member in &household.members {
                    ui.label(&member.email);
                    ui.label(match member.role {
                        MemberRole::Owner => "dono",
                        MemberRole::Member => "membro",
                    });
                    if me.as_deref() == Some(member.email.as_str()) {
                        ui.colored_label(tokens.text_muted, "você");
                    } else if owner && member.role == MemberRole::Member {
                        if ui.small_button("Remover").clicked() {
                            let id = member.user_id.clone();
                            send(session, state, "member.remove", Ok(json!({"userId": id})));
                        }
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                }
                for invite in &household.invites {
                    ui.label(&invite.email);
                    ui.colored_label(tokens.text_muted, "convidado");
                    if !owner {
                        ui.label("");
                    } else if ui.small_button("Cancelar convite").clicked() {
                        let id = invite.id.to_string();
                        send(session, state, "member.cancelInvite", Ok(json!({"id": id})));
                    }
                    ui.end_row();
                }
            });
            if !owner {
                ui.colored_label(
                    tokens.text_muted,
                    "Só o dono configura os exercícios, fecha ciclos e cuida dos membros.",
                );
                return;
            }
            ui.horizontal(|ui| {
                ui.label("Convidar por e-mail");
                ui.add(
                    egui::TextEdit::singleline(&mut state.invite_email)
                        .hint_text("pessoa@exemplo.com"),
                );
                if ui.button("Convidar").clicked() {
                    let email = state.invite_email.clone();
                    send(session, state, "member.invite", Ok(json!({"email": email})));
                }
            });
            ui.colored_label(
                tokens.text_muted,
                "A pessoa cria a conta com esse e-mail, confirma o e-mail e aceita o convite \
                 ao entrar. Membros lançam o dia a dia; só você configura os exercícios, \
                 fecha ciclos e cuida dos membros.",
            );
        });
}

fn years(ui: &mut egui::Ui, session: &mut Session, state: &mut SettingsState, tokens: Tokens) {
    ui.heading("Exercícios");
    let years = session.years().to_vec();
    let current = session.fiscal_year().map(|y| y.calendar().label());
    if years.is_empty() {
        ui.colored_label(tokens.text_muted, "Nenhum exercício ainda.");
    }
    egui::Grid::new("years").striped(true).show(ui, |ui| {
        for year in &years {
            ui.label(year.label.to_string());
            ui.label(state_label(year.state));
            match &year.calendar {
                Some(calendar) => {
                    let range = match (calendar.start(), calendar.end()) {
                        (Some(start), Some(end)) => {
                            format!("{} a {}", format::date(start), format::date(end))
                        }
                        _ => String::new(),
                    };
                    ui.label(range);
                    if current == Some(year.label) {
                        ui.colored_label(tokens.accent, "aberto");
                    } else if ui.button("Abrir").clicked() {
                        let id = year.id.to_string();
                        send(session, state, "year.open", Ok(json!({"id": id})));
                    }
                }
                None => {
                    ui.colored_label(tokens.text_muted, "sem ciclos");
                    ui.label("");
                }
            }
            ui.end_row();
        }
    });
    ui.add_space(6.0);
    if session.is_owner() && state.new_year.is_none() && ui.button("Novo exercício").clicked() {
        state.new_year = Some(YearDraft {
            label: String::new(),
            cycles: vec![Default::default()],
        });
    }
    if let Some(mut draft) = state.new_year.take() {
        let mut keep = true;
        egui::Frame::group(ui.style())
            .fill(tokens.bg_card)
            .show(ui, |ui| {
                ui.label("Novo exercício");
                ui.horizontal(|ui| {
                    ui.label("Ano");
                    ui.add(egui::TextEdit::singleline(&mut draft.label).desired_width(60.0));
                });
                cycles_editor(ui, &mut draft, "new_year_cycles", 0, &[]);
                ui.horizontal(|ui| {
                    if ui.button("Criar exercício").clicked() {
                        send(session, state, "year.create", draft.year_params());
                    }
                    if ui.button("Cancelar").clicked() {
                        keep = false;
                    }
                });
            });
        if keep {
            state.new_year = Some(draft);
        }
    }
}

/// Rows of start and end dates, with buttons to add and remove cycles. The first `kept` cycles
/// are not removed (a reopened year keeps them) and those `closed` keep their dates.
fn cycles_editor(ui: &mut egui::Ui, draft: &mut YearDraft, id: &str, kept: usize, closed: &[bool]) {
    let mut remove = None;
    egui::Grid::new(id).show(ui, |ui| {
        ui.label("Ciclo");
        ui.label("Início (dd/mm/aaaa)");
        ui.label("Fim");
        ui.end_row();
        for (index, cycle) in draft.cycles.iter_mut().enumerate() {
            ui.label((index + 1).to_string());
            // A fixed size: a grid cell is only as wide as its column was, and a column under a
            // short header ("Fim") would squeeze a date field down to a few digits.
            let size = egui::vec2(100.0, ui.spacing().interact_size.y);
            let open = !closed.get(index).copied().unwrap_or(false);
            for date in [&mut cycle.start, &mut cycle.end] {
                ui.add_enabled_ui(open, |ui| date_field(ui, date, size.x, false));
            }
            if !open {
                ui.label("fechado");
            } else if index >= kept && ui.small_button("Remover").clicked() {
                remove = Some(index);
            }
            ui.end_row();
        }
    });
    if let Some(index) = remove {
        draft.cycles.remove(index);
    }
    if ui.small_button("Adicionar ciclo").clicked() {
        draft.add_cycle();
    }
}

fn year(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut SettingsState,
    tokens: Tokens,
    book: &FiscalYearBook,
) {
    let configuring = book.state() == YearState::Configuring;
    let owner = session.is_owner();
    ui.heading(format!(
        "Exercício {} · {}",
        book.calendar().label(),
        state_label(book.state())
    ));
    if configuring && !owner {
        ui.colored_label(
            tokens.text_muted,
            "Este exercício está em configuração; só o dono da família o configura e inicia.",
        );
    } else if configuring {
        match book.config().validate() {
            Ok(()) => {
                ui.colored_label(tokens.status_online, "Configuração completa.");
                if let Some(note) = start_note(
                    book.calendar().label(),
                    session.previous_year_label(),
                    session.previous_year_open_cycles(),
                ) {
                    ui.colored_label(tokens.text_muted, note);
                }
                if ui.button("Iniciar exercício").clicked() {
                    send(session, state, "year.start", Ok(json!({})));
                }
                ui.colored_label(
                    tokens.text_muted,
                    "Depois de iniciado, a configuração fica congelada até o fim do exercício.",
                );
            }
            Err(missing) => {
                let message = session.explain(&missing.into());
                ui.colored_label(tokens.text_muted, format!("Para iniciar: {message}."));
            }
        }
    } else if book.state() == YearState::Reopened {
        reopened(ui, session, state, tokens, book, owner);
    } else if book.state() == YearState::Closed {
        ui.colored_label(
            tokens.text_muted,
            "Exercício encerrado: os lançamentos e a configuração ficam só para consulta.",
        );
        if owner && state.copy.is_none() && ui.button("Copiar para o próximo exercício").clicked()
        {
            state.copy = Some(YearDraft::next_after(book));
        }
    } else {
        ui.colored_label(
            tokens.text_muted,
            "A configuração está congelada enquanto o exercício opera; ajuste-a no próximo \
             exercício ou, até o fim do último ciclo, reabra este.",
        );
        if owner {
            ui.horizontal(|ui| {
                match session.check_enabled("year.reopen") {
                    Ok(_) => {
                        if ui.button("Reabrir para ajustes").clicked() {
                            send(session, state, "year.reopen", Ok(json!({})));
                        }
                    }
                    Err(err) => {
                        ui.add_enabled(false, egui::Button::new("Reabrir para ajustes"))
                            .on_disabled_hover_text(session.explain(&err));
                    }
                }
                if state.copy.is_none() && ui.button("Copiar para o próximo exercício").clicked()
                {
                    state.copy = Some(YearDraft::next_after(book));
                }
                match session.check_enabled("year.close") {
                    Ok(_) => {
                        if ui.button("Encerrar exercício").clicked() {
                            state.closing = true;
                        }
                    }
                    Err(err) => {
                        ui.add_enabled(false, egui::Button::new("Encerrar exercício"))
                            .on_disabled_hover_text(session.explain(&err));
                    }
                }
            });
            ui.colored_label(
                tokens.text_muted,
                "Reabrir pausa os lançamentos até a operação ser retomada; o que já tem lançamentos \
                 não muda de comportamento.",
            );
            ui.colored_label(tokens.text_muted, close_note(session.open_cycles()));
        }
    }
    confirm_close(ui, session, state, tokens, book);
    if let Some(mut draft) = state.copy.take() {
        let mut keep = true;
        egui::Frame::group(ui.style())
            .fill(tokens.bg_card)
            .show(ui, |ui| {
                ui.label("Próximo exercício: cópia das contas, seções e lançamentos recorrentes, para ajustar.");
                ui.horizontal(|ui| {
                    ui.label("Ano");
                    ui.add(egui::TextEdit::singleline(&mut draft.label).desired_width(60.0));
                });
                cycles_editor(ui, &mut draft, "copy_cycles", 0, &[]);
                ui.horizontal(|ui| {
                    if ui.button("Copiar").clicked() {
                        send(session, state, "year.copyToNext", draft.year_params());
                    }
                    if ui.button("Cancelar").clicked() {
                        keep = false;
                    }
                });
            });
        if keep {
            state.copy = Some(draft);
        }
    }

    ui.add_space(8.0);
    // Only the owner sets the year up; members see it as it is.
    let editable = (configuring || book.state() == YearState::Reopened) && owner;
    cycles(ui, session, state, tokens, book, editable);
    accounts(ui, session, state, tokens, book, editable);
    sections(ui, session, state, tokens, book, editable);
    templates(ui, session, state, tokens, book, editable);
}

/// Asks before closing the year, which cannot be undone.
fn confirm_close(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut SettingsState,
    tokens: Tokens,
    book: &FiscalYearBook,
) {
    if !state.closing {
        return;
    }
    // Another year may have been opened, or this one changed, since the dialog opened.
    if session.check_enabled("year.close").is_err() {
        state.closing = false;
        return;
    }
    let label = book.calendar().label();
    let modal = egui::Modal::new(egui::Id::new("confirm_close_year")).show(ui.ctx(), |ui| {
        ui.set_max_width(360.0);
        ui.heading(format!("Encerrar o exercício {label}?"));
        ui.add_space(6.0);
        ui.label(
            "Ele fica só para consulta: ninguém lança nele, e ele não reabre para ajustes nem \
             recebe ciclos novos.",
        );
        ui.colored_label(tokens.over_budget, "Esta ação não pode ser desfeita.");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let cancel = ui.button("Cancelar").clicked();
            let confirm = ui.button(format!("Encerrar {label}")).clicked();
            (cancel, confirm)
        })
        .inner
    });
    let (cancel, confirm) = modal.inner;
    if confirm {
        state.closing = false;
        send(session, state, "year.close", Ok(json!({})));
    } else if cancel || modal.should_close() {
        state.closing = false;
    }
}

/// A year reopened to adjust its configuration: what may change, and the way back to operation.
fn reopened(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut SettingsState,
    tokens: Tokens,
    book: &FiscalYearBook,
    owner: bool,
) {
    ui.colored_label(
        tokens.over_budget,
        "Exercício reaberto para ajustes: ninguém lança até a operação ser retomada.",
    );
    if !owner {
        return;
    }
    ui.colored_label(
        tokens.text_muted,
        "Contas e seções que já têm lançamentos só mudam de nome (seções também de ordem e \
         exibição). Ciclos abertos mudam de datas (os lançamentos ficam nos seus ciclos), mas o \
         exercício começa no mesmo dia; ciclos fechados não mudam e novos vão depois do último. \
         Lançamentos recorrentes e o que ainda não foi usado mudam à vontade.",
    );
    match book.config().validate() {
        Ok(()) => {
            if ui.button("Retomar operação").clicked() {
                send(session, state, "year.resume", Ok(json!({})));
            }
        }
        Err(missing) => {
            let message = session.explain(&missing.into());
            ui.colored_label(tokens.text_muted, format!("Para retomar: {message}."));
        }
    }
}

fn cycles(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut SettingsState,
    tokens: Tokens,
    book: &FiscalYearBook,
    editable: bool,
) {
    let calendar = book.calendar();
    egui::CollapsingHeader::new(format!("Ciclos ({})", calendar.cycles().len()))
        .default_open(true)
        .show(ui, |ui| {
            if let Some(mut draft) = state.cycles.take() {
                let mut keep = true;
                // A reopened year keeps its cycles; the closed ones keep their dates too.
                let (kept, closed) = if book.state() == YearState::Reopened {
                    let count = calendar.cycles().len();
                    (
                        count,
                        (0..count).map(|i| session.is_cycle_closed(i)).collect(),
                    )
                } else {
                    (0, Vec::new())
                };
                cycles_editor(ui, &mut draft, "edit_cycles", kept, &closed);
                ui.horizontal(|ui| {
                    if ui.button("Salvar ciclos").clicked() {
                        send(session, state, "year.setCycles", draft.set_cycles_params());
                    }
                    if ui.button("Cancelar").clicked() {
                        keep = false;
                    }
                });
                if keep {
                    state.cycles = Some(draft);
                }
                return;
            }
            egui::Grid::new("cycles").striped(true).show(ui, |ui| {
                for (index, cycle) in calendar.cycles().iter().enumerate() {
                    ui.label((index + 1).to_string());
                    ui.label(format!(
                        "{} a {}",
                        format::date(cycle.start()),
                        format::date(cycle.end())
                    ));
                    ui.colored_label(tokens.text_muted, format!("{} dias", cycle.days()));
                    ui.end_row();
                }
            });
            if editable && ui.button("Editar ciclos").clicked() {
                state.cycles = Some(YearDraft::from_calendar(calendar));
            }
        });
}

fn accounts(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut SettingsState,
    tokens: Tokens,
    book: &FiscalYearBook,
    editable: bool,
) {
    let list = &book.config().accounts;
    egui::CollapsingHeader::new(format!("Contas de dinheiro ({})", list.len()))
        .default_open(true)
        .show(ui, |ui| {
            egui::Grid::new("accounts").striped(true).show(ui, |ui| {
                for account in list {
                    ui.label(&account.name);
                    if editable {
                        ui.horizontal(|ui| {
                            if ui.small_button("Editar").clicked() {
                                state.account = Some(AccountDraft::from_account(account));
                            }
                            if ui.small_button("Remover").clicked() {
                                let id = account.id.to_string();
                                send(session, state, "account.remove", Ok(json!({"id": id})));
                            }
                        });
                    }
                    let kind = match account.kind {
                        AccountKind::Checking => "conta corrente".to_string(),
                        AccountKind::Card {
                            closing_day,
                            due_day,
                            paid_from,
                        } => format!(
                            "cartão: fecha dia {closing_day}, vence dia {due_day}, pago por {}",
                            account_name(list, Some(&paid_from.to_string()))
                        ),
                    };
                    ui.label(kind);
                    let is_carried =
                        book.state() == YearState::Configuring && session.is_carried(account.id);
                    ui.label(opening_text(
                        account.opening_balance,
                        is_carried,
                        session.previous_year_label(),
                        session.carried_opening(account.id),
                    ));
                    ui.end_row();
                }
            });
            if !editable {
                return;
            }
            if state.account.is_none() && ui.button("Nova conta").clicked() {
                state.account = Some(AccountDraft::new_account());
            }
            if let Some(mut draft) = state.account.take() {
                let mut keep = true;
                egui::Frame::group(ui.style())
                    .fill(tokens.bg_card)
                    .show(ui, |ui| {
                        egui::Grid::new("account_form").show(ui, |ui| {
                            ui.label("Nome");
                            ui.text_edit_singleline(&mut draft.name);
                            ui.end_row();
                            ui.label("Tipo");
                            ui.horizontal(|ui| {
                                ui.radio_value(&mut draft.is_card, false, "Conta corrente");
                                ui.radio_value(&mut draft.is_card, true, "Cartão de crédito");
                            });
                            ui.end_row();
                            if draft.is_card {
                                ui.label("Dia de fechamento");
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.closing_day)
                                        .desired_width(40.0),
                                );
                                ui.end_row();
                                ui.label("Dia de vencimento");
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.due_day)
                                        .desired_width(40.0),
                                );
                                ui.end_row();
                                ui.label("Pago pela conta");
                                egui::ComboBox::from_id_salt("paid_from")
                                    .selected_text(account_name(list, draft.paid_from.as_deref()))
                                    .show_ui(ui, |ui| {
                                        for payer in list.iter().filter(|a| !a.is_card()) {
                                            ui.selectable_value(
                                                &mut draft.paid_from,
                                                Some(payer.id.to_string()),
                                                &payer.name,
                                            );
                                        }
                                    });
                                ui.end_row();
                            }
                            ui.label("Saldo inicial (R$)");
                            if carried(session, draft.id.as_deref()) {
                                // Carried when the year starts; the typed value is replaced.
                                ui.label("o saldo final do exercício anterior");
                            } else {
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.opening_balance)
                                        .desired_width(120.0),
                                );
                            }
                            ui.end_row();
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Salvar conta").clicked() {
                                send(session, state, "account.save", draft.params());
                            }
                            if ui.button("Cancelar").clicked() {
                                keep = false;
                            }
                        });
                    });
                if keep {
                    state.account = Some(draft);
                }
            }
        });
}

fn sections(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut SettingsState,
    tokens: Tokens,
    book: &FiscalYearBook,
    editable: bool,
) {
    let config = book.config();
    let mut list: Vec<_> = config.sections.iter().collect();
    list.sort_by_key(|s| s.order);
    egui::CollapsingHeader::new(format!("Seções ({})", list.len()))
        .default_open(true)
        .show(ui, |ui| {
            egui::Grid::new("sections").striped(true).show(ui, |ui| {
                for section in &list {
                    ui.label(section.order.to_string());
                    ui.label(&section.name);
                    if editable {
                        ui.horizontal(|ui| {
                            if ui.small_button("Editar").clicked() {
                                state.section = Some(SectionDraft::from_section(section));
                            }
                            if ui.small_button("Remover").clicked() {
                                let id = section.id.to_string();
                                send(session, state, "section.remove", Ok(json!({"id": id})));
                            }
                        });
                    }
                    ui.colored_label(
                        tokens.text_muted,
                        format!(
                            "{} · {} · {} · efetivação {}{}{}",
                            display_label(section.display),
                            direction_label(section.direction),
                            account_name(&config.accounts, Some(&section.means.to_string())),
                            settlement_label(section.settlement),
                            section.budget.map_or_else(String::new, |b| format!(
                                " · orçamento R$ {}",
                                format::amount(b)
                            )),
                            if section.installments_allowed {
                                " · parcelamento"
                            } else {
                                ""
                            },
                        ),
                    );
                    ui.end_row();
                }
            });
            if !editable {
                return;
            }
            if state.section.is_none() && ui.button("Nova seção").clicked() {
                state.section = Some(SectionDraft::new_section(list.len()));
            }
            if let Some(mut draft) = state.section.take() {
                let mut keep = true;
                egui::Frame::group(ui.style())
                    .fill(tokens.bg_card)
                    .show(ui, |ui| {
                        egui::Grid::new("section_form").show(ui, |ui| {
                            ui.label("Nome");
                            ui.text_edit_singleline(&mut draft.name);
                            ui.end_row();
                            ui.label("Ordem");
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.order).desired_width(40.0),
                            );
                            ui.end_row();
                            ui.label("Exibição");
                            ui.horizontal(|ui| {
                                for display in
                                    [SectionDisplay::PrincipalRows, SectionDisplay::Subsheet]
                                {
                                    ui.radio_value(
                                        &mut draft.display,
                                        display,
                                        display_label(display),
                                    );
                                }
                            });
                            ui.end_row();
                            ui.label("Direção");
                            ui.horizontal(|ui| {
                                for direction in [Direction::In, Direction::Out, Direction::Both] {
                                    ui.radio_value(
                                        &mut draft.direction,
                                        direction,
                                        direction_label(direction),
                                    );
                                }
                            });
                            ui.end_row();
                            ui.label("Meio");
                            egui::ComboBox::from_id_salt("means")
                                .selected_text(account_name(
                                    &config.accounts,
                                    draft.means.as_deref(),
                                ))
                                .show_ui(ui, |ui| {
                                    for account in &config.accounts {
                                        ui.selectable_value(
                                            &mut draft.means,
                                            Some(account.id.to_string()),
                                            &account.name,
                                        );
                                    }
                                });
                            ui.end_row();
                            ui.label("Efetivação");
                            ui.horizontal(|ui| {
                                for settlement in [
                                    Settlement::OnExecute,
                                    Settlement::Immediate,
                                    Settlement::OnStatementPayment,
                                ] {
                                    ui.radio_value(
                                        &mut draft.settlement,
                                        settlement,
                                        settlement_label(settlement),
                                    );
                                }
                            });
                            ui.end_row();
                            ui.label("Controle de saldo");
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut draft.has_budget, "orçamento por ciclo (R$)");
                                if draft.has_budget {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut draft.budget)
                                            .desired_width(100.0),
                                    );
                                }
                            });
                            ui.end_row();
                            ui.label("Parcelamento");
                            ui.checkbox(
                                &mut draft.installments_allowed,
                                "aceita compras parceladas",
                            );
                            ui.end_row();
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Salvar seção").clicked() {
                                send(session, state, "section.save", draft.params());
                            }
                            if ui.button("Cancelar").clicked() {
                                keep = false;
                            }
                        });
                    });
                if keep {
                    state.section = Some(draft);
                }
            }
        });
}

fn templates(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut SettingsState,
    tokens: Tokens,
    book: &FiscalYearBook,
    editable: bool,
) {
    let config = book.config();
    let section_name = |id: Option<&str>| {
        id.and_then(|id| config.sections.iter().find(|s| s.id.to_string() == id))
            .map_or_else(|| "(escolha)".to_string(), |s| s.name.clone())
    };
    let title = format!("Lançamentos recorrentes ({})", config.templates.len());
    egui::CollapsingHeader::new(title)
        .default_open(true)
        .show(ui, |ui| {
            egui::Grid::new("templates").striped(true).show(ui, |ui| {
                for template in &config.templates {
                    ui.label(&template.description);
                    if editable {
                        ui.horizontal(|ui| {
                            if ui.small_button("Editar").clicked() {
                                state.template = Some(TemplateDraft::from_template(template));
                            }
                            if ui.small_button("Remover").clicked() {
                                let id = template.id.to_string();
                                send(session, state, "template.remove", Ok(json!({"id": id})));
                            }
                        });
                    }
                    ui.label(section_name(Some(&template.section.to_string())));
                    ui.label(flow_label(template.flow));
                    ui.label(format!("R$ {}", format::amount(template.estimated)));
                    ui.end_row();
                }
            });
            if !editable {
                return;
            }
            if state.template.is_none() && ui.button("Novo lançamento recorrente").clicked() {
                state.template = Some(TemplateDraft::new_template());
            }
            if let Some(mut draft) = state.template.take() {
                let mut keep = true;
                egui::Frame::group(ui.style())
                    .fill(tokens.bg_card)
                    .show(ui, |ui| {
                        egui::Grid::new("template_form").show(ui, |ui| {
                            ui.label("Descrição");
                            ui.text_edit_singleline(&mut draft.description);
                            ui.end_row();
                            ui.label("Seção");
                            egui::ComboBox::from_id_salt("template_section")
                                .selected_text(section_name(draft.section.as_deref()))
                                .show_ui(ui, |ui| {
                                    for section in &config.sections {
                                        ui.selectable_value(
                                            &mut draft.section,
                                            Some(section.id.to_string()),
                                            &section.name,
                                        );
                                    }
                                });
                            ui.end_row();
                            ui.label("Movimento");
                            ui.horizontal(|ui| {
                                ui.radio_value(&mut draft.flow, Flow::In, "entrada");
                                ui.radio_value(&mut draft.flow, Flow::Out, "saída");
                            });
                            ui.end_row();
                            ui.label("Valor estimado (R$)");
                            ui.add(
                                egui::TextEdit::singleline(&mut draft.estimated)
                                    .desired_width(120.0),
                            );
                            ui.end_row();
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Salvar lançamento recorrente").clicked() {
                                send(session, state, "template.save", draft.params());
                            }
                            if ui.button("Cancelar").clicked() {
                                keep = false;
                            }
                        });
                    });
                if keep {
                    state.template = Some(draft);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    use super::cycles_editor;
    use crate::forms::{CycleDraft, YearDraft};

    #[test]
    fn a_cycles_end_date_field_is_as_wide_as_its_start() {
        let mut draft = YearDraft {
            label: "2027".to_string(),
            cycles: vec![CycleDraft {
                start: "24/12/2026".to_string(),
                end: "23/01/2027".to_string(),
            }],
        };
        let mut harness = Harness::new_ui(|ui| cycles_editor(ui, &mut draft, "cycles", 0, &[]));
        harness.run();
        let widths: Vec<f64> = harness
            .query_all_by_role(egui::accesskit::Role::TextInput)
            .filter_map(|node| node.accesskit_node().raw_bounds())
            .map(|rect| rect.width())
            .collect();
        let [start, end] = widths[..] else {
            panic!("two date fields, got {widths:?}")
        };
        assert!(end >= start - 1.0, "start {start}, end {end}");
    }

    #[test]
    fn a_reopened_years_closed_cycle_is_locked_and_none_is_removed() {
        let cycle = |start: &str, end: &str| CycleDraft {
            start: start.to_string(),
            end: end.to_string(),
        };
        let mut draft = YearDraft {
            label: "2027".to_string(),
            cycles: vec![
                cycle("24/12/2026", "27/01/2027"),
                cycle("28/01/2027", "24/02/2027"),
                cycle("25/02/2027", ""),
            ],
        };
        let mut harness =
            Harness::new_ui(|ui| cycles_editor(ui, &mut draft, "cycles", 2, &[true, false]));
        harness.run();
        let disabled: Vec<bool> = harness
            .query_all_by_role(egui::accesskit::Role::TextInput)
            .map(|node| node.accesskit_node().is_disabled())
            .collect();
        assert_eq!(disabled, [true, true, false, false, false, false]);
        assert!(harness.query_by_label("fechado").is_some());
        // Only the cycle added after the last may go.
        assert_eq!(harness.query_all_by_label("Remover").count(), 1);
    }
}
