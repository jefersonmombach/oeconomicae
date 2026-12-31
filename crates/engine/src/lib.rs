#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

mod auth_cmds;
mod backup_cmds;
mod card_cmds;
mod carry;
mod clock;
pub mod commands;
mod config_cmds;
mod demo;
mod health;
mod ids;
mod member_cmds;
mod params;
mod record_cmds;
mod year_cmds;

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

pub use backup_cmds::Backup;
pub use card_cmds::default_statement_dates;
pub use clock::{Clock, FixedClock};
pub use health::{Check, Condition, HEALTH_INTERVAL_SECONDS, Service, ServiceHealth};
pub use ids::{IdSource, SequentialIds};
use oeconomicae_analytics::{AnalyticsError, Records};
/// The cycle view's numbers.
pub use oeconomicae_analytics::{
    BalanceHistory, BudgetStatus, CardStatement, Column, CycleTotals, ItemReport, Movement,
    MovementKind, Period, Report, Reserve, SectionReport, SubsheetTotal, Totals, statement_amount,
    statement_total,
};
use oeconomicae_model::{
    AccountId, Adjustment, Budget, CycleId, Entry, EntryId, FiscalYearBook, FiscalYearId,
    HouseholdId, InstallmentPlan, ModelError, MoneyAccount, SectionId, Statement, Transfer,
    YearState,
};
use oeconomicae_money::Money;
use oeconomicae_storage::{
    EntryAuthorship, LoadedYear, Method, RowWriter, StorageError, YearSummary,
};
pub use oeconomicae_storage::{
    FontSize, Household, HttpTransport, Invite, Member, MemberRole, PendingInvite, SupabaseClient,
    SupabaseConfig, SupabaseSession, TokenStore,
};
use oeconomicae_time::{CivilDate, Cycle, LocalDateTime, Timestamp};
/// Command params and results are JSON values.
pub use serde_json::{Value, json};

use commands::CommandSpec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    UnknownCommand(String),
    CommandDisabled {
        id: String,
        reason: String,
    },
    InvalidParams(String),
    SupabaseNotConfigured,
    Auth(String),
    /// No fiscal year is loaded.
    NoFiscalYear,
    Model(ModelError),
    Analytics(AnalyticsError),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCommand(id) => write!(f, "comando desconhecido: {id}"),
            Self::CommandDisabled { id, reason } => {
                write!(f, "comando indisponível ({id}): {reason}")
            }
            // The message already says what is wrong, in the words the screen uses.
            Self::InvalidParams(msg) => write!(f, "{msg}"),
            Self::SupabaseNotConfigured => {
                write!(
                    f,
                    "Supabase não configurado (passe --config <arquivo>.properties)"
                )
            }
            Self::Auth(msg) => write!(f, "{msg}"),
            Self::NoFiscalYear => write!(f, "nenhum exercício carregado"),
            Self::Model(err) => write!(f, "{err}"),
            Self::Analytics(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for EngineError {}

impl From<ModelError> for EngineError {
    fn from(value: ModelError) -> Self {
        Self::Model(value)
    }
}

impl From<AnalyticsError> for EngineError {
    fn from(value: AnalyticsError) -> Self {
        Self::Analytics(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewSummary {
    pub today: CivilDate,
    /// Label of the loaded fiscal year, if any.
    pub fiscal_year: Option<i32>,
    /// The cycle that holds today and its index in the year, if a fiscal year is loaded and
    /// contains it.
    pub current_cycle: Option<(usize, Cycle)>,
    pub account_count: usize,
    pub supabase_configured: bool,
    pub supabase_connected: bool,
    /// A sign-in request is on its way.
    pub signing_in: bool,
    /// The fiscal year is being loaded from Supabase.
    pub loading_year: bool,
    /// A change is being written to Supabase.
    pub saving: bool,
    /// The signed-in user's household is known (they may have to create one).
    pub has_household: bool,
    /// State of the loaded fiscal year.
    pub year_state: Option<YearState>,
    pub user_email: Option<String>,
    pub user_display_name: Option<String>,
    /// The theme the signed-in user chose (`true` for dark); `None` until they choose one.
    pub dark_theme: Option<bool>,
    /// The font size the signed-in user chose; `None` until they choose one.
    pub font_size: Option<FontSize>,
}

/// Who created an entry and who changed it last, as the household reads it: e-mails and the
/// device's local time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authorship {
    pub created: Stamp,
    /// `None` while the entry is as it was created.
    pub changed: Option<Stamp>,
}

/// One change of an entry: by whom and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    /// The e-mail of who did it; `None` when not known (a row from before authorship was
    /// recorded, or an account since deleted).
    pub by: Option<String>,
    pub at: LocalDateTime,
}

/// The records of the loaded fiscal year.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct YearData {
    pub entries: Vec<Entry>,
    pub transfers: Vec<Transfer>,
    pub adjustments: Vec<Adjustment>,
    pub budgets: Vec<Budget>,
    pub statements: Vec<Statement>,
    pub installment_plans: Vec<InstallmentPlan>,
}

impl YearData {
    pub fn records(&self) -> Records<'_> {
        Records {
            entries: &self.entries,
            transfers: &self.transfers,
            adjustments: &self.adjustments,
            budgets: &self.budgets,
            statements: &self.statements,
        }
    }
}

/// What happened to a request since the last [`Session::poll`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    /// Signed in, with the password or by resuming the saved sign-in.
    SignedIn,
    SignInFailed(String),
    /// The server ended the session (its refresh was refused); the user must sign in again.
    SignedOut(String),
    /// The account was created and Auth sent a confirmation e-mail to this address; the user
    /// signs in after confirming.
    ConfirmationSent(String),
    /// Signed in, but the sign-in could not be saved for the next run.
    NotRemembered(String),
    /// The fiscal year with this label was loaded from Supabase.
    YearLoaded(i32),
    /// The household has no fiscal year with cycles yet.
    NoFiscalYear,
    /// The signed-in user belongs to no household yet (and the invitations waiting for them,
    /// if any, are listed).
    NoHousehold,
    YearLoadFailed(String),
    /// A change was written; the year is reloaded next.
    Saved,
    SaveFailed(String),
    /// A display preference (theme, font size) could not be kept in the user's profile; it
    /// applies until sign-out.
    PreferenceNotSaved(String),
    /// The backup asked for is complete, to be saved as a file.
    BackupReady(Backup),
    BackupFailed(String),
}

/// What the user is waiting for from Supabase ([`Session::waiting`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waiting {
    /// A sign-in, a sign-up or the saved sign-in being resumed.
    SigningIn,
    /// A change (a record, the configuration, a display preference) being written.
    Saving,
    /// The household or a fiscal year being read, also after each change.
    Loading,
    /// Everything the household has being read for a backup: a change meanwhile would spoil it.
    BackingUp,
}

/// Why an Auth request was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuthRequest {
    /// Password sign-in.
    SignIn,
    /// Refresh of the saved sign-in at startup.
    Resume,
    /// Refresh of the current session before its access token expires.
    Refresh,
}

/// A finished network request, delivered by its callback (from another thread natively).
#[derive(Debug)]
enum Completion {
    Auth {
        request: AuthRequest,
        /// The value of `Session::auth_epoch` when the request left; a sign-out in between
        /// makes the answer stale.
        epoch: u64,
        result: Result<SupabaseSession, StorageError>,
    },
    SignUp {
        epoch: u64,
        email: String,
        result: Result<Option<SupabaseSession>, StorageError>,
    },
    Households {
        epoch: u64,
        result: Result<Vec<Household>, StorageError>,
    },
    Invites {
        epoch: u64,
        result: Result<Vec<PendingInvite>, StorageError>,
    },
    /// The household read again to learn members who joined since it was loaded.
    Members {
        epoch: u64,
        result: Result<Vec<Household>, StorageError>,
    },
    Years {
        epoch: u64,
        result: Result<Vec<YearSummary>, StorageError>,
    },
    Written {
        epoch: u64,
        /// What to load once the write is done.
        then: AfterWrite,
        /// The write must have changed a row (an update or delete by id).
        expects_row: bool,
        result: Result<Value, StorageError>,
    },
    Year {
        epoch: u64,
        /// Boxed: a year is much larger than the other completions.
        result: Result<Box<LoadedYear>, StorageError>,
    },
    /// A display preference kept in the user's profile.
    Profile {
        epoch: u64,
        result: Result<(), StorageError>,
    },
    /// A service answered a health check, or failed to. Not tied to the sign-in's epoch: it
    /// says nothing about the user.
    Health { service: Service, check: Check },
    Backup {
        epoch: u64,
        result: Result<Backup, StorageError>,
    },
    /// The year the loaded one (`for_year`) was copied from.
    Previous {
        epoch: u64,
        for_year: FiscalYearId,
        result: Result<Box<LoadedYear>, StorageError>,
    },
}

/// Where a fiscal year copied from another came from: that year, and for each of its money
/// accounts and sections copied from there, the one it was copied from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Lineage {
    pub copied_from: Option<FiscalYearId>,
    pub accounts: BTreeMap<AccountId, AccountId>,
    pub sections: BTreeMap<SectionId, SectionId>,
}

/// What a write needs from Supabase.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Write {
    /// A PostgREST request on a table.
    Rest {
        method: Method,
        table: &'static str,
        query: Vec<(&'static str, String)>,
        body: Option<Value>,
    },
    /// A database function.
    Rpc { function: &'static str, args: Value },
}

/// What is loaded after a successful write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AfterWrite {
    /// This fiscal year, which then becomes the one shown.
    Year(FiscalYearId),
    /// Everything from the household on (after creating or joining a household, or changing
    /// its members), keeping the year shown.
    Household,
}

/// A refresh starts this long before the access token expires (or halfway through a shorter
/// lifetime).
const REFRESH_MARGIN_SECONDS: u64 = 60;
/// After a refresh fails for a reason other than the server refusing it, the next try waits
/// this long.
const REFRESH_RETRY_SECONDS: i64 = 30;

/// Core session facade separating financial state from the UI shell.
///
/// Network requests do not block: a command starts one, its result arrives in the session's
/// inbox, and [`Session::poll`] applies it.
#[derive(Debug)]
pub struct Session {
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdSource>,
    year: Option<(FiscalYearBook, YearData)>,
    /// The loaded year's row id (`None` for the demo year).
    year_id: Option<FiscalYearId>,
    /// The loaded year's cycle row ids, in calendar order.
    cycle_ids: Vec<CycleId>,
    /// Whether each cycle of the loaded year is closed, in calendar order.
    closed_cycles: Vec<bool>,
    /// Where the loaded year came from, when it was copied.
    lineage: Lineage,
    /// The year the loaded one was copied from, loaded with it while it is configuring: what
    /// it hands over when it starts.
    previous: Option<Box<LoadedYear>>,
    /// The signed-in user's household, once known.
    household: Option<Household>,
    /// The invitations waiting for a signed-in user who belongs to no household.
    pending_invites: Vec<PendingInvite>,
    /// Who created and last changed each entry of the loaded year.
    authorship: BTreeMap<EntryId, EntryAuthorship>,
    /// The household's fiscal years, as last listed.
    years: Vec<YearSummary>,
    /// A write is on its way.
    saving: bool,
    /// A backup is being read.
    backing_up: bool,
    /// The year to load once the year list comes back (after a write), instead of choosing.
    open_after_list: Option<FiscalYearId>,
    /// How the services the app depends on have been answering.
    health: health::Health,
    supabase: Option<SupabaseClient>,
    supabase_session: Option<SupabaseSession>,
    /// Where the sign-in is remembered between runs, if anywhere.
    token_store: Option<Arc<dyn TokenStore>>,
    /// A password sign-in or a resume is on its way.
    signing_in: bool,
    /// A refresh of the current session is on its way.
    refreshing: bool,
    /// The household's members are being read again.
    refreshing_members: bool,
    /// The user's theme is being written to their profile.
    /// Display preferences on their way to the user's profile.
    saving_profile: u32,
    /// The year list or a fiscal year is on its way.
    loading_year: bool,
    /// When the current session should be refreshed (Unix seconds).
    refresh_at: Option<i64>,
    /// Bumped by each sign-out, so answers to earlier requests are dropped.
    auth_epoch: u64,
    inbox_tx: Sender<Completion>,
    inbox_rx: Receiver<Completion>,
}

impl Session {
    /// An empty session: no fiscal year until one is loaded, and no Supabase project unless
    /// `supabase` is given. `ids` gives the ids of the rows the session creates.
    pub fn new(
        clock: Arc<dyn Clock>,
        ids: Arc<dyn IdSource>,
        supabase: Option<SupabaseClient>,
    ) -> Self {
        let (inbox_tx, inbox_rx) = mpsc::channel();
        Self {
            clock,
            ids,
            year: None,
            year_id: None,
            cycle_ids: Vec::new(),
            closed_cycles: Vec::new(),
            lineage: Lineage::default(),
            previous: None,
            household: None,
            pending_invites: Vec::new(),
            authorship: BTreeMap::new(),
            years: Vec::new(),
            saving: false,
            backing_up: false,
            open_after_list: None,
            health: health::Health::default(),
            supabase,
            supabase_session: None,
            token_store: None,
            signing_in: false,
            refreshing: false,
            refreshing_members: false,
            saving_profile: 0,
            loading_year: false,
            refresh_at: None,
            auth_epoch: 0,
            inbox_tx,
            inbox_rx,
        }
    }

    /// Remembers sign-ins in `store` from now on, and resumes the one saved there for this
    /// Supabase project, if any; the outcome arrives through [`Session::poll`]. A token saved
    /// for another project is never sent.
    pub fn set_token_store(&mut self, store: Arc<dyn TokenStore>) {
        let saved = store.load().ok().flatten();
        self.token_store = Some(store);
        let Some(client) = self.supabase.clone() else {
            return;
        };
        if self.supabase_session.is_some() || self.signing_in {
            return;
        }
        let Some(token) = saved.and_then(|saved| saved_refresh_token(&saved, client.config()))
        else {
            return;
        };
        self.signing_in = true;
        client.refresh_session(&token, self.reply_to(AuthRequest::Resume));
    }

    /// Applies the requests that finished since the last call, starts a refresh when the access
    /// token is about to expire, and says what happened. Call it every frame.
    pub fn poll(&mut self) -> Vec<SessionEvent> {
        let mut events = Vec::new();
        while let Ok(completion) = self.inbox_rx.try_recv() {
            match completion {
                Completion::Auth {
                    request,
                    epoch,
                    result,
                } => {
                    if epoch == self.auth_epoch {
                        self.apply_auth(request, result, &mut events);
                    }
                }
                Completion::SignUp {
                    epoch,
                    email,
                    result,
                } => {
                    if epoch == self.auth_epoch {
                        self.apply_sign_up(email, result, &mut events);
                    }
                }
                Completion::Households { epoch, result } => {
                    if epoch == self.auth_epoch {
                        self.apply_households(result, &mut events);
                    }
                }
                Completion::Members { epoch, result } => {
                    if epoch == self.auth_epoch {
                        self.refreshing_members = false;
                        // Only an answer about the same household replaces it; anything else
                        // waits for the next full load.
                        if let Ok(mut households) = result
                            && households.len() == 1
                            && households.first().map(|h| h.id) == self.household_id()
                        {
                            self.household = households.pop();
                        }
                    }
                }
                Completion::Invites { epoch, result } => {
                    if epoch == self.auth_epoch {
                        self.loading_year = false;
                        match result {
                            Ok(invites) => self.pending_invites = invites,
                            Err(err) => events.push(SessionEvent::YearLoadFailed(format!(
                                "os convites não puderam ser lidos: {err}"
                            ))),
                        }
                        events.push(SessionEvent::NoHousehold);
                    }
                }
                Completion::Years { epoch, result } => {
                    if epoch == self.auth_epoch {
                        self.apply_years(result, &mut events);
                    }
                }
                Completion::Written {
                    epoch,
                    then,
                    expects_row,
                    result,
                } => {
                    if epoch == self.auth_epoch {
                        self.apply_write(then, expects_row, result, &mut events);
                    }
                }
                Completion::Year { epoch, result } => {
                    if epoch == self.auth_epoch {
                        self.loading_year = false;
                        match result {
                            Ok(loaded) => self.apply_year(*loaded, &mut events),
                            Err(err) => events.push(SessionEvent::YearLoadFailed(err.to_string())),
                        }
                    }
                }
                Completion::Profile { epoch, result } => {
                    if epoch == self.auth_epoch {
                        self.saving_profile = self.saving_profile.saturating_sub(1);
                        if let Err(err) = result {
                            events.push(SessionEvent::PreferenceNotSaved(err.to_string()));
                        }
                    }
                }
                Completion::Health { service, check } => self.health.record(service, check),
                Completion::Backup { epoch, result } => {
                    if epoch == self.auth_epoch {
                        self.backing_up = false;
                        events.push(match result {
                            Ok(backup) => SessionEvent::BackupReady(backup),
                            Err(err) => SessionEvent::BackupFailed(err.to_string()),
                        });
                    }
                }
                Completion::Previous {
                    epoch,
                    for_year,
                    result,
                } => {
                    if epoch == self.auth_epoch && self.year_id == Some(for_year) {
                        self.loading_year = false;
                        match result {
                            Ok(previous) => self.previous = Some(previous),
                            Err(err) => events.push(SessionEvent::YearLoadFailed(format!(
                                "o exercício anterior não pôde ser carregado: {err}"
                            ))),
                        }
                    }
                }
            }
        }
        self.refresh_if_due();
        events
    }

    /// True while a request has not come back.
    pub fn is_busy(&self) -> bool {
        self.signing_in
            || self.refreshing
            || self.loading_year
            || self.saving
            || self.backing_up
            || self.refreshing_members
            || self.saving_profile > 0
            || self.health.is_checking()
    }

    /// What the user has to wait for before acting again, if anything: from the moment a change
    /// is sent until the year read after it is loaded. Requests the session makes on its own
    /// (a token refresh, the member list) are not waited for.
    pub fn waiting(&self) -> Option<Waiting> {
        if self.signing_in {
            Some(Waiting::SigningIn)
        } else if self.saving || self.saving_profile > 0 {
            Some(Waiting::Saving)
        } else if self.loading_year {
            Some(Waiting::Loading)
        } else if self.backing_up {
            Some(Waiting::BackingUp)
        } else {
            None
        }
    }

    /// Seconds until [`Session::poll`] has work to start (a refresh), if it has any; the UI
    /// wakes up by then.
    pub fn seconds_until_due(&self) -> Option<u64> {
        if self.refreshing {
            return None;
        }
        let wait = self
            .refresh_at?
            .saturating_sub(self.clock.now_unix_seconds());
        Some(u64::try_from(wait).unwrap_or(0))
    }

    fn apply_auth(
        &mut self,
        request: AuthRequest,
        result: Result<SupabaseSession, StorageError>,
        events: &mut Vec<SessionEvent>,
    ) {
        match request {
            AuthRequest::SignIn | AuthRequest::Resume => self.signing_in = false,
            AuthRequest::Refresh => self.refreshing = false,
        }
        match (request, result) {
            (_, Ok(session)) => {
                let save = self.accept_session(session);
                if request != AuthRequest::Refresh {
                    events.push(SessionEvent::SignedIn);
                    self.begin_load_year();
                }
                if let Err(err) = save {
                    events.push(SessionEvent::NotRemembered(err.to_string()));
                }
            }
            (AuthRequest::SignIn, Err(err)) => {
                events.push(SessionEvent::SignInFailed(err.to_string()));
            }
            (AuthRequest::Resume, Err(err)) => {
                let message = if matches!(err, StorageError::AuthFailed(_)) {
                    self.forget_saved_sign_in();
                    "a sessão anterior expirou; entre de novo".to_string()
                } else {
                    format!("não foi possível retomar a sessão: {err}")
                };
                events.push(SessionEvent::SignInFailed(message));
            }
            (AuthRequest::Refresh, Err(StorageError::AuthFailed(_))) => {
                self.end_session();
                self.forget_saved_sign_in();
                events.push(SessionEvent::SignedOut(
                    "a sessão expirou; entre de novo".to_string(),
                ));
            }
            (AuthRequest::Refresh, Err(_)) => {
                // Offline or the server failed: keep the session and try again soon.
                self.refresh_at = Some(
                    self.clock
                        .now_unix_seconds()
                        .saturating_add(REFRESH_RETRY_SECONDS),
                );
            }
        }
    }

    /// Starts loading what the signed-in user sees: their household, its fiscal years, then
    /// the year to show.
    fn begin_load_year(&mut self) {
        let (Some(client), Some(session)) = (&self.supabase, &self.supabase_session) else {
            return;
        };
        let inbox = self.inbox_tx.clone();
        let epoch = self.auth_epoch;
        self.loading_year = true;
        client.list_households(
            &session.access_token,
            Box::new(move |result| {
                let _ = inbox.send(Completion::Households { epoch, result });
            }),
        );
    }

    fn apply_sign_up(
        &mut self,
        email: String,
        result: Result<Option<SupabaseSession>, StorageError>,
        events: &mut Vec<SessionEvent>,
    ) {
        self.signing_in = false;
        match result {
            Ok(Some(session)) => {
                let save = self.accept_session(session);
                events.push(SessionEvent::SignedIn);
                self.begin_load_year();
                if let Err(err) = save {
                    events.push(SessionEvent::NotRemembered(err.to_string()));
                }
            }
            Ok(None) => events.push(SessionEvent::ConfirmationSent(email)),
            Err(err) => events.push(SessionEvent::SignInFailed(err.to_string())),
        }
    }

    fn apply_households(
        &mut self,
        result: Result<Vec<Household>, StorageError>,
        events: &mut Vec<SessionEvent>,
    ) {
        match result {
            Ok(households) if households.is_empty() => {
                self.household = None;
                self.forget_year();
                self.years.clear();
                self.list_invites();
            }
            Ok(mut households) if households.len() == 1 => {
                self.household = households.pop();
                self.pending_invites.clear();
                self.list_years();
            }
            Ok(_) => {
                self.loading_year = false;
                events.push(SessionEvent::YearLoadFailed(
                    "mais de uma família por usuário ainda não é suportado".to_string(),
                ));
            }
            Err(err) => {
                self.loading_year = false;
                events.push(SessionEvent::YearLoadFailed(err.to_string()));
            }
        }
    }

    /// Lists the invitations waiting for the signed-in user (who belongs to no household).
    fn list_invites(&mut self) {
        let (Some(client), Some(session)) = (&self.supabase, &self.supabase_session) else {
            self.loading_year = false;
            return;
        };
        let inbox = self.inbox_tx.clone();
        let epoch = self.auth_epoch;
        self.loading_year = true;
        client.my_invites(
            &session.access_token,
            Box::new(move |result| {
                let _ = inbox.send(Completion::Invites { epoch, result });
            }),
        );
    }

    fn list_years(&mut self) {
        let (Some(client), Some(session)) = (&self.supabase, &self.supabase_session) else {
            self.loading_year = false;
            return;
        };
        let inbox = self.inbox_tx.clone();
        let epoch = self.auth_epoch;
        self.loading_year = true;
        client.list_years(
            &session.access_token,
            Box::new(move |result| {
                let _ = inbox.send(Completion::Years { epoch, result });
            }),
        );
    }

    fn apply_years(
        &mut self,
        result: Result<Vec<YearSummary>, StorageError>,
        events: &mut Vec<SessionEvent>,
    ) {
        let wanted = self.open_after_list.take();
        let chosen = match result {
            Ok(years) => {
                let chosen = match wanted {
                    Some(id) if years.iter().any(|y| y.id == id && y.calendar.is_some()) => {
                        Ok(Some(id))
                    }
                    _ => choose_year(&years, self.clock.today()),
                };
                self.years = years;
                chosen
            }
            Err(err) => Err(err.to_string()),
        };
        match chosen {
            Ok(Some(id)) => self.load_year(id),
            Ok(None) => {
                self.loading_year = false;
                events.push(SessionEvent::NoFiscalYear);
            }
            Err(err) => {
                self.loading_year = false;
                events.push(SessionEvent::YearLoadFailed(err));
            }
        }
    }

    /// Shows a year read from Supabase; while it configures and was copied from another, loads
    /// that one too.
    fn apply_year(&mut self, loaded: LoadedYear, events: &mut Vec<SessionEvent>) {
        events.push(SessionEvent::YearLoaded(loaded.book.calendar().label()));
        self.year_id = Some(loaded.id);
        self.cycle_ids.clone_from(&loaded.cycle_ids);
        self.closed_cycles.clone_from(&loaded.closed_cycles);
        self.lineage = Lineage {
            copied_from: loaded.copied_from,
            accounts: loaded.account_origins.clone(),
            sections: loaded.section_origins.clone(),
        };
        self.previous = None;
        self.authorship.clone_from(&loaded.authorship);
        if self.has_unknown_authors() {
            self.refresh_members();
        }
        let previous = match loaded.book.state() {
            YearState::Configuring => loaded.copied_from,
            _ => None,
        };
        let id = loaded.id;
        self.year = Some(year_parts(loaded));
        if let Some(previous) = previous {
            self.load_previous(previous, id);
        }
    }

    /// True when an entry of the loaded year names a user the household's member list does not
    /// hold: someone who joined after it was read (or left since).
    fn has_unknown_authors(&self) -> bool {
        let Some(household) = &self.household else {
            return false;
        };
        self.authorship
            .values()
            .flat_map(|a| [&a.created_by, &a.updated_by])
            .flatten()
            .any(|user| !household.members.iter().any(|m| &m.user_id == user))
    }

    /// Reads the household again, in the background, for its current members.
    fn refresh_members(&mut self) {
        let (Some(client), Some(session)) = (&self.supabase, &self.supabase_session) else {
            return;
        };
        if self.refreshing_members {
            return;
        }
        let inbox = self.inbox_tx.clone();
        let epoch = self.auth_epoch;
        self.refreshing_members = true;
        client.list_households(
            &session.access_token,
            Box::new(move |result| {
                let _ = inbox.send(Completion::Members { epoch, result });
            }),
        );
    }

    /// Loads `previous`, the year `for_year` was copied from.
    fn load_previous(&mut self, previous: FiscalYearId, for_year: FiscalYearId) {
        let (Some(client), Some(session)) = (&self.supabase, &self.supabase_session) else {
            return;
        };
        let inbox = self.inbox_tx.clone();
        let epoch = self.auth_epoch;
        self.loading_year = true;
        client.load_year(
            &session.access_token,
            previous,
            Box::new(move |result| {
                let _ = inbox.send(Completion::Previous {
                    epoch,
                    for_year,
                    result: result.map(Box::new),
                });
            }),
        );
    }

    /// Where the loaded year came from, when it was copied.
    pub(crate) fn lineage(&self) -> &Lineage {
        &self.lineage
    }

    /// The year the loaded one was copied from, once loaded (only while the loaded year
    /// configures).
    pub(crate) fn previous_year(&self) -> Option<&LoadedYear> {
        self.previous.as_deref()
    }

    /// The label of the year the loaded one was copied from, once loaded (only while the
    /// loaded year configures).
    pub fn previous_year_label(&self) -> Option<i32> {
        self.previous.as_ref().map(|p| p.book.calendar().label())
    }

    /// How many cycles of the year the loaded one was copied from are still open, once loaded.
    pub fn previous_year_open_cycles(&self) -> Option<usize> {
        self.previous
            .as_ref()
            .map(|p| p.closed_cycles.iter().filter(|closed| !**closed).count())
    }

    /// True when `account` was copied from the previous year: its opening balance is not typed
    /// but carried from its origin's closing when the year starts.
    pub fn is_carried(&self, account: AccountId) -> bool {
        self.lineage.accounts.contains_key(&account)
    }

    /// The balance `account` will open with, when it is carried: its origin's balance at the
    /// end of the previous year (once that year is loaded).
    pub fn carried_opening(&self, account: AccountId) -> Option<Money> {
        let origin = self.lineage.accounts.get(&account)?;
        let previous = self.previous.as_deref()?;
        carry::closing_balance(previous, *origin).ok()
    }

    /// Loads fiscal year `id`, which then becomes the one shown.
    pub(crate) fn load_year(&mut self, id: FiscalYearId) {
        let (Some(client), Some(session)) = (&self.supabase, &self.supabase_session) else {
            self.loading_year = false;
            return;
        };
        let inbox = self.inbox_tx.clone();
        let epoch = self.auth_epoch;
        self.loading_year = true;
        client.load_year(
            &session.access_token,
            id,
            Box::new(move |result| {
                let _ = inbox.send(Completion::Year {
                    epoch,
                    result: result.map(Box::new),
                });
            }),
        );
    }

    /// Sends `write`; once it is done, reloads what `then` says. The outcome arrives through
    /// [`Session::poll`] as `Saved` or `SaveFailed`.
    pub(crate) fn begin_write(
        &mut self,
        write: Write,
        then: AfterWrite,
    ) -> Result<(), EngineError> {
        let client = self
            .supabase
            .clone()
            .ok_or(EngineError::SupabaseNotConfigured)?;
        let token = self
            .supabase_session
            .as_ref()
            .map(|s| s.access_token.clone())
            .ok_or_else(|| EngineError::Auth("nenhuma sessão ativa".to_string()))?;
        let inbox = self.inbox_tx.clone();
        let epoch = self.auth_epoch;
        let expects_row = matches!(
            &write,
            Write::Rest {
                method: Method::Patch | Method::Delete,
                ..
            }
        );
        let on_done: oeconomicae_storage::OnDone<Value> = Box::new(move |result| {
            let _ = inbox.send(Completion::Written {
                epoch,
                then,
                expects_row,
                result,
            });
        });
        self.saving = true;
        match write {
            Write::Rest {
                method,
                table,
                query,
                body,
            } => {
                let query: Vec<(&str, &str)> =
                    query.iter().map(|(k, v)| (*k, v.as_str())).collect();
                client.rest(&token, method, table, &query, body.as_ref(), on_done);
            }
            Write::Rpc { function, args } => client.rpc(&token, function, &args, on_done),
        }
        Ok(())
    }

    fn apply_write(
        &mut self,
        then: AfterWrite,
        expects_row: bool,
        result: Result<Value, StorageError>,
        events: &mut Vec<SessionEvent>,
    ) {
        self.saving = false;
        let result = result.map_err(|err| err.to_string()).and_then(|value| {
            let changed = value.as_array().is_some_and(|rows| !rows.is_empty());
            if expects_row && !changed {
                Err("o registro não existe mais; o exercício foi recarregado".to_string())
            } else {
                Ok(())
            }
        });
        match result {
            Ok(()) => events.push(SessionEvent::Saved),
            Err(err) => events.push(SessionEvent::SaveFailed(err)),
        }
        // Reloaded either way, so what is shown is what the server holds: the year list (a
        // year may have been created), then the year.
        match then {
            AfterWrite::Year(id) => {
                self.open_after_list = Some(id);
                self.list_years();
            }
            AfterWrite::Household => {
                self.open_after_list = self.year_id;
                self.begin_load_year();
            }
        }
    }

    /// A new row id from the injected source.
    pub(crate) fn new_id(&self) -> Result<uuid::Uuid, EngineError> {
        self.ids
            .new_id()
            .map_err(|err| EngineError::InvalidParams(format!("sem identificador novo: {err}")))
    }

    /// The writer for the loaded year's rows, and the year's id (only for a year read from
    /// Supabase).
    pub(crate) fn row_writer(&self) -> Result<(RowWriter, FiscalYearId), EngineError> {
        let year = self.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
        let id = self.year_id.ok_or(EngineError::NoFiscalYear)?;
        Ok((
            RowWriter {
                year: id,
                household: year.household(),
            },
            id,
        ))
    }

    pub(crate) fn household_id(&self) -> Option<HouseholdId> {
        self.household.as_ref().map(|h| h.id)
    }

    /// The signed-in user's household, once known, with its members and pending invitations.
    pub fn household(&self) -> Option<&Household> {
        self.household.as_ref()
    }

    /// The invitations waiting for the signed-in user, while they belong to no household.
    pub fn pending_invites(&self) -> &[PendingInvite] {
        &self.pending_invites
    }

    /// The signed-in user's Auth id.
    pub(crate) fn user_id(&self) -> Option<&str> {
        self.supabase_session.as_ref().map(|s| s.user_id.as_str())
    }

    /// True when the signed-in user owns their household: they configure fiscal years, close
    /// cycles and manage members.
    pub fn is_owner(&self) -> bool {
        let (Some(household), Some(user)) = (&self.household, self.user_id()) else {
            return false;
        };
        household
            .members
            .iter()
            .any(|m| m.user_id == user && m.role == MemberRole::Owner)
    }

    /// Who created entry `id` and who changed it last, when the database recorded it. A user
    /// no longer in the household reads as unknown.
    pub fn entry_authorship(&self, id: EntryId) -> Option<Authorship> {
        let raw = self.authorship.get(&id)?;
        let stamp = |by: &Option<String>, at: Timestamp| -> Option<Stamp> {
            let at = at.local(self.clock.utc_offset_seconds(at)).ok()?;
            let by = by.as_ref().and_then(|user| {
                self.household
                    .as_ref()?
                    .members
                    .iter()
                    .find(|m| &m.user_id == user)
                    .map(|m| m.email.clone())
            });
            Some(Stamp { by, at })
        };
        let created = stamp(&raw.created_by, raw.created_at)?;
        let changed = if raw.updated_at > raw.created_at {
            stamp(&raw.updated_by, raw.updated_at)
        } else {
            None
        };
        Some(Authorship { created, changed })
    }

    /// The household's fiscal years, as last listed.
    pub fn years(&self) -> &[YearSummary] {
        &self.years
    }

    pub(crate) fn year_id(&self) -> Option<FiscalYearId> {
        self.year_id
    }

    /// The row id of cycle `index` of the loaded year.
    pub(crate) fn cycle_id(&self, index: usize) -> Option<CycleId> {
        self.cycle_ids.get(index).copied()
    }

    /// True when cycle `index` of the loaded year is closed (its records are locked).
    pub fn is_cycle_closed(&self, index: usize) -> bool {
        self.closed_cycles.get(index).copied().unwrap_or(false)
    }

    /// How many cycles of the loaded year are still open (it closes once none is).
    pub fn open_cycles(&self) -> usize {
        self.fiscal_year().map_or(0, |year| {
            (0..year.calendar().cycles().len())
                .filter(|index| !self.is_cycle_closed(*index))
                .count()
        })
    }

    /// `Ok` while signed in with nothing on its way: when a change can be sent.
    pub(crate) fn ready_to_write(&self) -> Result<(), String> {
        if self.supabase.is_none() {
            Err("Supabase não configurado".to_string())
        } else if self.supabase_session.is_none() {
            Err("nenhuma sessão ativa".to_string())
        } else if self.saving || self.loading_year || self.signing_in || self.backing_up {
            Err("aguarde a operação em andamento".to_string())
        } else {
            Ok(())
        }
    }

    /// Makes `session` current, schedules its refresh and saves its refresh token.
    fn accept_session(&mut self, session: SupabaseSession) -> Result<(), StorageError> {
        let lifetime = session.expires_in;
        let lead = if lifetime > 2 * REFRESH_MARGIN_SECONDS {
            lifetime - REFRESH_MARGIN_SECONDS
        } else {
            lifetime / 2
        };
        self.refresh_at = Some(
            self.clock
                .now_unix_seconds()
                .saturating_add(i64::try_from(lead).unwrap_or(i64::MAX)),
        );
        let saved = match (&self.token_store, &self.supabase) {
            (Some(store), Some(client)) => store.save(
                &json!({"url": client.config().url, "refresh_token": session.refresh_token})
                    .to_string(),
            ),
            _ => Ok(()),
        };
        self.supabase_session = Some(session);
        saved
    }

    fn refresh_if_due(&mut self) {
        let (Some(client), Some(session), Some(due)) =
            (&self.supabase, &self.supabase_session, self.refresh_at)
        else {
            return;
        };
        if self.refreshing || self.clock.now_unix_seconds() < due {
            return;
        }
        let (client, token) = (client.clone(), session.refresh_token.clone());
        self.refreshing = true;
        client.refresh_session(&token, self.reply_to(AuthRequest::Refresh));
    }

    /// A callback that sends an Auth answer to the inbox, tagged with the current epoch.
    fn reply_to(&self, request: AuthRequest) -> oeconomicae_storage::OnDone<SupabaseSession> {
        let inbox = self.inbox_tx.clone();
        let epoch = self.auth_epoch;
        Box::new(move |result| {
            // The session may be gone by now; then nobody needs the result.
            let _ = inbox.send(Completion::Auth {
                request,
                epoch,
                result,
            });
        })
    }

    /// Drops the loaded year.
    fn forget_year(&mut self) {
        self.year = None;
        self.year_id = None;
        self.cycle_ids.clear();
        self.closed_cycles.clear();
        self.lineage = Lineage::default();
        self.previous = None;
        self.authorship.clear();
    }

    /// Drops the current session, the data it loaded and anything still on its way for it.
    fn end_session(&mut self) {
        self.supabase_session = None;
        self.forget_year();
        self.household = None;
        self.pending_invites.clear();
        self.years.clear();
        self.saving = false;
        self.open_after_list = None;
        self.refresh_at = None;
        self.refreshing = false;
        self.refreshing_members = false;
        self.saving_profile = 0;
        self.signing_in = false;
        self.loading_year = false;
        self.auth_epoch = self.auth_epoch.wrapping_add(1);
    }

    fn forget_saved_sign_in(&self) {
        if let Some(store) = &self.token_store {
            // If this fails the token stays on the device, but a refused or revoked token is
            // refused again on the next resume, which then retries the clear.
            let _ = store.clear();
        }
    }

    /// Starts creating an account; the outcome arrives through [`Session::poll`].
    pub(crate) fn begin_sign_up(&mut self, email: &str, password: &str) -> Result<(), EngineError> {
        let client = self
            .supabase
            .clone()
            .ok_or(EngineError::SupabaseNotConfigured)?;
        let inbox = self.inbox_tx.clone();
        let epoch = self.auth_epoch;
        let address = email.trim().to_string();
        self.signing_in = true;
        client.sign_up(
            email,
            password,
            Box::new(move |result| {
                let _ = inbox.send(Completion::SignUp {
                    epoch,
                    email: address,
                    result,
                });
            }),
        );
        Ok(())
    }

    /// Starts signing in; the outcome arrives through [`Session::poll`].
    pub(crate) fn begin_sign_in(&mut self, email: &str, password: &str) -> Result<(), EngineError> {
        let client = self
            .supabase
            .clone()
            .ok_or(EngineError::SupabaseNotConfigured)?;
        self.signing_in = true;
        client.sign_in_with_password(email, password, self.reply_to(AuthRequest::SignIn));
        Ok(())
    }

    /// Loads the synthetic demo household (`--demo`), with a fiscal year that holds today.
    pub fn load_demo(&mut self) -> Result<(), EngineError> {
        let (book, data) = demo::household(self.clock.today())?;
        self.show_year(book, data);
        Ok(())
    }

    /// Shows a fiscal year that is not in Supabase (the demo, tests). It is read-only: with no
    /// row ids, nothing can be written to it.
    pub fn show_year(&mut self, book: FiscalYearBook, data: YearData) {
        self.year = Some((book, data));
        self.year_id = None;
        self.cycle_ids.clear();
        self.closed_cycles.clear();
        self.lineage = Lineage::default();
        self.previous = None;
        self.authorship.clear();
    }

    pub fn today(&self) -> CivilDate {
        self.clock.today()
    }

    /// Now on the user's wall clock; `None` when it is out of the calendar's range.
    pub fn now(&self) -> Option<LocalDateTime> {
        self.local_time(Timestamp::from_unix_seconds(self.clock.now_unix_seconds()))
    }

    /// `at` on the user's wall clock; `None` when it is out of the calendar's range.
    pub fn local_time(&self, at: Timestamp) -> Option<LocalDateTime> {
        at.local(self.clock.utc_offset_seconds(at)).ok()
    }

    pub fn fiscal_year(&self) -> Option<&FiscalYearBook> {
        self.year.as_ref().map(|(year, _)| year)
    }

    pub fn year_data(&self) -> Option<&YearData> {
        self.year.as_ref().map(|(_, data)| data)
    }

    /// Index and dates of the cycle that holds today.
    pub fn current_cycle(&self) -> Option<(usize, Cycle)> {
        let calendar = self.fiscal_year()?.calendar();
        let today = self.today();
        let index = calendar.cycle_index_of(today)?;
        calendar.cycles().get(index).map(|c| (index, *c))
    }

    /// The cycle view's numbers for `account` in cycle `cycle`.
    pub fn cycle_totals(
        &self,
        account: AccountId,
        cycle: usize,
    ) -> Result<CycleTotals, EngineError> {
        let (year, data) = self.year.as_ref().ok_or(EngineError::NoFiscalYear)?;
        Ok(oeconomicae_analytics::cycle_totals(
            year,
            &data.records(),
            account,
            cycle,
        )?)
    }

    /// The entries of `section` in cycle `cycle`, by date.
    pub fn entries_in(&self, section: SectionId, cycle: usize) -> Vec<Entry> {
        let Some(data) = self.year_data() else {
            return Vec::new();
        };
        let mut entries: Vec<Entry> = data
            .entries
            .iter()
            .filter(|e| e.section == section && e.cycle == cycle)
            .cloned()
            .collect();
        entries.sort_by_key(|e| (e.date, e.id));
        entries
    }

    /// `section`'s budget in cycle `cycle` and how much of it is used; `None` without a budget.
    pub fn budget_status(
        &self,
        section: SectionId,
        cycle: usize,
    ) -> Result<Option<BudgetStatus>, EngineError> {
        let (year, data) = self.year.as_ref().ok_or(EngineError::NoFiscalYear)?;
        Ok(oeconomicae_analytics::budget_status(
            year,
            &data.records(),
            section,
            cycle,
        )?)
    }

    /// The cycle a new entry in `section` goes in unless the user picks another: today's (the
    /// first before the year, the last after it), or for a card section the next one, whose
    /// statement is still open. `None` without a loaded year with cycles.
    pub fn suggested_cycle(&self, section: SectionId) -> Option<usize> {
        let year = self.fiscal_year()?;
        let calendar = year.calendar();
        let last = calendar.cycles().len().checked_sub(1)?;
        let current = calendar.default_cycle_index(self.today());
        let counts_in = year
            .config()
            .section(section)
            .map_or(current, |s| s.settlement.spending_cycle(current));
        Some(counts_in.min(last))
    }

    /// The usual closing and due dates of `card`'s statement paid in cycle `cycle` (from the
    /// card's closing and due days), to pre-fill a new statement.
    pub fn default_statement(
        &self,
        card: AccountId,
        cycle: usize,
    ) -> Option<(CivilDate, CivilDate)> {
        let year = self.fiscal_year()?;
        let kind = year.config().account(card)?.kind;
        let range = year.calendar().cycles().get(cycle).copied()?;
        card_cmds::default_statement_dates(kind, range)
    }

    /// The loaded year's sections and items as inflows and outflows, for one cycle or the year.
    pub fn report(&self, period: Period) -> Result<Report, EngineError> {
        let (year, data) = self.year.as_ref().ok_or(EngineError::NoFiscalYear)?;
        Ok(oeconomicae_analytics::report(
            year,
            &data.records(),
            period,
        )?)
    }

    /// Each money account's balance at the end of every cycle of the loaded year.
    pub fn balance_history(&self) -> Result<Vec<BalanceHistory>, EngineError> {
        let (year, data) = self.year.as_ref().ok_or(EngineError::NoFiscalYear)?;
        Ok(oeconomicae_analytics::balance_history(
            year,
            &data.records(),
        )?)
    }

    /// What moved `account`'s balance in the loaded year, each line with the balance after it.
    pub fn movements(&self, account: AccountId) -> Result<Vec<Movement>, EngineError> {
        let (year, data) = self.year.as_ref().ok_or(EngineError::NoFiscalYear)?;
        Ok(oeconomicae_analytics::movements(
            year,
            &data.records(),
            account,
        )?)
    }

    /// Balance of `account` at the end of cycle `through` (`usize::MAX`: with everything
    /// settled so far).
    pub fn balance(&self, account: AccountId, through: usize) -> Result<Money, EngineError> {
        let (year, data) = self.year.as_ref().ok_or(EngineError::NoFiscalYear)?;
        Ok(oeconomicae_analytics::balance(
            year,
            &data.records(),
            account,
            through,
        )?)
    }

    /// What `bank`, the balance the bank shows, has over `account`'s computed balance at the end
    /// of cycle `cycle`: the adjustment that closing the cycle records.
    pub fn closing_difference(
        &self,
        account: AccountId,
        cycle: usize,
        bank: Money,
    ) -> Result<Money, EngineError> {
        let computed = self.balance(account, cycle)?;
        Ok(bank.checked_sub(computed).map_err(ModelError::from)?)
    }

    /// `card`'s statement paid in cycle `cycle`, its items and their total.
    pub fn card_statement(
        &self,
        card: AccountId,
        cycle: usize,
    ) -> Result<CardStatement, EngineError> {
        let (year, data) = self.year.as_ref().ok_or(EngineError::NoFiscalYear)?;
        Ok(oeconomicae_analytics::card_statement(
            year,
            &data.records(),
            card,
            cycle,
        )?)
    }

    /// The names of the cards with purchases of cycle `cycle` not paid yet, on a statement or
    /// waiting for one. The cycle closes only without them: they could not be paid afterwards.
    pub fn cards_to_pay(&self, cycle: usize) -> Vec<&str> {
        let Some((year, data)) = self.year.as_ref() else {
            return Vec::new();
        };
        let config = year.config();
        config
            .accounts
            .iter()
            .filter(|account| {
                account.is_card()
                    && data.entries.iter().any(|entry| {
                        entry.cycle == cycle
                            && !entry.is_settled()
                            && config
                                .section(entry.section)
                                .is_some_and(|section| section.means == account.id)
                    })
            })
            .map(|account| account.name.as_str())
            .collect()
    }

    /// Makes `session` current, as a successful sign-in does (without an event).
    pub fn set_supabase_session(&mut self, session: SupabaseSession) -> Result<(), EngineError> {
        self.accept_session(session)
            .map_err(|err| EngineError::Auth(err.to_string()))
    }

    /// Signs out here and on the server, and forgets the saved sign-in.
    /// Keeps `dark` as the signed-in user's theme, in their profile; it applies at once, and a
    /// failure arrives as [`SessionEvent::PreferenceNotSaved`].
    pub(crate) fn save_theme(&mut self, dark: bool) -> Result<(), EngineError> {
        self.save_preference(|session, client, on_done| {
            session.dark_theme = Some(dark);
            client.save_theme(&session.access_token, dark, on_done);
        })
    }

    /// Keeps `size` as the signed-in user's font size, in their profile, as
    /// [`Session::save_theme`] keeps the theme.
    pub(crate) fn save_font_size(&mut self, size: FontSize) -> Result<(), EngineError> {
        self.save_preference(|session, client, on_done| {
            session.font_size = Some(size);
            client.save_font_size(&session.access_token, size, on_done);
        })
    }

    /// Applies a display preference to the signed-in session and sends it with `send`.
    fn save_preference(
        &mut self,
        send: impl FnOnce(&mut SupabaseSession, &SupabaseClient, oeconomicae_storage::OnDone<()>),
    ) -> Result<(), EngineError> {
        let (Some(client), Some(session)) = (&self.supabase, &mut self.supabase_session) else {
            return Err(EngineError::Auth("nenhuma sessão ativa".to_string()));
        };
        let inbox = self.inbox_tx.clone();
        let epoch = self.auth_epoch;
        self.saving_profile = self.saving_profile.saturating_add(1);
        send(
            session,
            client,
            Box::new(move |result| {
                let _ = inbox.send(Completion::Profile { epoch, result });
            }),
        );
        Ok(())
    }

    pub(crate) fn sign_out(&mut self) {
        if let (Some(client), Some(session)) = (&self.supabase, &self.supabase_session) {
            // Revokes the refresh token; nothing waits for the answer.
            client.sign_out(&session.access_token, Box::new(|_| {}));
        }
        self.end_session();
        self.forget_saved_sign_in();
    }

    /// Money accounts of the loaded fiscal year (none without one).
    pub fn accounts(&self) -> &[MoneyAccount] {
        self.fiscal_year()
            .map_or(&[], |year| year.config().accounts.as_slice())
    }

    pub fn overview(&self) -> OverviewSummary {
        OverviewSummary {
            today: self.today(),
            fiscal_year: self.fiscal_year().map(|y| y.calendar().label()),
            current_cycle: self.current_cycle(),
            account_count: self.accounts().len(),
            supabase_configured: self.supabase.is_some(),
            supabase_connected: self.supabase_session.is_some(),
            signing_in: self.signing_in,
            loading_year: self.loading_year,
            saving: self.saving,
            has_household: self.household.is_some(),
            year_state: self.fiscal_year().map(FiscalYearBook::state),
            user_email: self.supabase_session.as_ref().map(|s| s.email.clone()),
            user_display_name: self
                .supabase_session
                .as_ref()
                .and_then(|s| s.display_name.clone()),
            dark_theme: self.supabase_session.as_ref().and_then(|s| s.dark_theme),
            font_size: self.supabase_session.as_ref().and_then(|s| s.font_size),
        }
    }

    /// `err` as the user should read it: the ids of the loaded year's accounts and sections
    /// replaced by their names.
    pub fn explain(&self, err: &EngineError) -> String {
        let mut text = err.to_string();
        if let Some(year) = self.fiscal_year() {
            let config = year.config();
            let names = config
                .accounts
                .iter()
                .map(|a| (a.id.to_string(), &a.name))
                .chain(config.sections.iter().map(|s| (s.id.to_string(), &s.name)));
            for (id, name) in names {
                text = text.replace(&id, &format!("“{name}”"));
            }
        }
        text
    }

    /// All registered commands.
    pub fn commands(&self) -> &'static [CommandSpec] {
        commands::registry()
    }

    /// `Ok` when the command exists and can run now; otherwise why not.
    pub fn check_enabled(&self, id: &str) -> Result<&'static CommandSpec, EngineError> {
        let spec = commands::find(id).ok_or_else(|| EngineError::UnknownCommand(id.to_string()))?;
        (spec.enabled)(self).map_err(|reason| EngineError::CommandDisabled {
            id: id.to_string(),
            reason,
        })?;
        Ok(spec)
    }

    /// Runs a registered command. Unknown ids, disabled commands and bad params return `Err`.
    pub fn dispatch(&mut self, id: &str, params: &Value) -> Result<Value, EngineError> {
        let spec = self.check_enabled(id)?;
        (spec.run)(self, params)
    }
}

/// The fiscal year to show on `today`: the one whose cycles hold it, else the latest with cycles.
/// Years without cycles are still being set up and are skipped. Years of more than one
/// household are not supported yet.
fn choose_year(years: &[YearSummary], today: CivilDate) -> Result<Option<FiscalYearId>, String> {
    let usable: Vec<&YearSummary> = years.iter().filter(|y| y.calendar.is_some()).collect();
    if let Some(first) = usable.first()
        && usable.iter().any(|y| y.household != first.household)
    {
        return Err("mais de uma família por usuário ainda não é suportado".to_string());
    }
    let holding_today = usable
        .iter()
        .find(|y| y.calendar.as_ref().is_some_and(|c| c.contains(today)));
    let latest = usable.iter().max_by_key(|y| y.label);
    Ok(holding_today.or(latest).map(|y| y.id))
}

fn year_parts(loaded: LoadedYear) -> (FiscalYearBook, YearData) {
    (
        loaded.book,
        YearData {
            entries: loaded.entries,
            transfers: loaded.transfers,
            adjustments: loaded.adjustments,
            budgets: loaded.budgets,
            statements: loaded.statements,
            installment_plans: loaded.installment_plans,
        },
    )
}

/// The refresh token saved for the project at `config`, if `saved` holds one.
fn saved_refresh_token(saved: &str, config: &SupabaseConfig) -> Option<String> {
    let value: Value = serde_json::from_str(saved).ok()?;
    if value.get("url")?.as_str()? != config.url {
        return None;
    }
    let token = value.get("refresh_token")?.as_str()?;
    (!token.is_empty() && token.chars().count() <= oeconomicae_storage::MAX_REFRESH_TOKEN_CHARS)
        .then(|| token.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(y: i32, m: u8, d: u8) -> Arc<dyn Clock> {
        Arc::new(FixedClock(CivilDate::new(y, m, d).unwrap()))
    }

    #[test]
    fn a_new_session_has_no_data_until_a_year_is_loaded() {
        let mut session =
            Session::new(clock(2026, 12, 2), Arc::new(SequentialIds::default()), None);
        let overview = session.overview();
        assert_eq!(overview.fiscal_year, None);
        assert_eq!(overview.current_cycle, None);
        assert_eq!(overview.account_count, 0);
        assert!(!overview.supabase_configured);
        assert_eq!(
            session.cycle_totals(AccountId::from_u128(1), 0),
            Err(EngineError::NoFiscalYear)
        );
        assert_eq!(
            session.dispatch("nonexistent.cmd", &Value::Null),
            Err(EngineError::UnknownCommand("nonexistent.cmd".to_string()))
        );
    }

    #[test]
    fn the_demo_year_holds_today_whatever_the_date() {
        for (y, m, d) in [(2026, 12, 2), (2026, 12, 24), (2027, 1, 1), (2024, 2, 29)] {
            let mut session =
                Session::new(clock(y, m, d), Arc::new(SequentialIds::default()), None);
            session.load_demo().unwrap();
            let today = CivilDate::new(y, m, d).unwrap();
            let (index, cycle) = session.current_cycle().unwrap();
            assert!(cycle.contains(today));
            assert_eq!(session.overview().account_count, 3);
            let totals = session
                .cycle_totals(AccountId::from_u128(1), index)
                .unwrap();
            assert!(totals.closing_actual > totals.carried_actual);
        }
    }

    #[test]
    fn session_tracks_supabase_config_and_sign_out() {
        let cfg = SupabaseConfig {
            url: "https://example.supabase.co".to_string(),
            anon_key: "anon-key".to_string(),
        };
        let client = SupabaseClient::new(cfg, oeconomicae_storage::platform_transport());
        let mut session = Session::new(
            clock(2026, 12, 2),
            Arc::new(SequentialIds::default()),
            Some(client),
        );
        assert!(session.overview().supabase_configured);
        session
            .set_supabase_session(SupabaseSession {
                access_token: "tok".to_string(),
                refresh_token: "ref".to_string(),
                user_id: "uid".to_string(),
                email: "user@example.com".to_string(),
                display_name: Some("Maria".to_string()),
                dark_theme: None,
                font_size: None,
                expires_in: 3600,
            })
            .unwrap();
        assert!(session.overview().supabase_connected);
        assert_eq!(
            session.overview().user_email.as_deref(),
            Some("user@example.com")
        );
        assert!(session.dispatch("auth.signOut", &Value::Null).is_ok());
        assert!(!session.overview().supabase_connected);
        assert!(matches!(
            session.dispatch("auth.signOut", &Value::Null),
            Err(EngineError::CommandDisabled { .. })
        ));
    }
}
