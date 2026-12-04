//! Household members (`docs/gaps.md` G13): the owner invites by e-mail, withdraws an invitation
//! or removes a member; whoever signs in with an invited, verified e-mail accepts it.

use serde_json::{Value, json};
use uuid::Uuid;

use crate::commands::CommandSpec;
use crate::params;
use crate::record_cmds::invalid;
use crate::year_cmds::owner;
use crate::{AfterWrite, EngineError, MemberRole, Session, Write};

/// Longest e-mail Auth accepts in practice (and the database's check).
const MAX_EMAIL_CHARS: usize = 254;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "member.invite",
            label: "Convidar",
            menu: &[],
            shortcut: None,
            params: r#"{"email":string}"#,
            enabled: owner,
            run: invite,
        },
        CommandSpec {
            id: "member.cancelInvite",
            label: "Cancelar convite",
            menu: &[],
            shortcut: None,
            params: r#"{"id":uuid}"#,
            enabled: owner,
            run: cancel_invite,
        },
        CommandSpec {
            id: "member.remove",
            label: "Remover da família",
            menu: &[],
            shortcut: None,
            params: r#"{"userId":uuid}"#,
            enabled: owner,
            run: remove,
        },
        CommandSpec {
            id: "invite.accept",
            label: "Aceitar convite",
            menu: &[],
            shortcut: None,
            params: r#"{"id":uuid}"#,
            enabled: can_accept,
            run: accept,
        },
    ]
}

fn can_accept(session: &Session) -> Result<(), String> {
    session.ready_to_write()?;
    if session.household_id().is_some() {
        Err("você já faz parte de uma família".to_string())
    } else if session.pending_invites().is_empty() {
        Err("nenhum convite para você".to_string())
    } else {
        Ok(())
    }
}

/// A plausible e-mail address, in lower case: something before and after one `@`, with a dot
/// in the domain. Auth is the judge of the rest.
fn email(map: &serde_json::Map<String, Value>) -> Result<String, EngineError> {
    let email = params::text(map, "email")?.to_lowercase();
    let plausible = email.chars().count() <= MAX_EMAIL_CHARS
        && !email.chars().any(char::is_whitespace)
        && email.split_once('@').is_some_and(|(user, domain)| {
            !user.is_empty() && !domain.contains('@') && domain.contains('.')
        });
    if plausible {
        Ok(email)
    } else {
        Err(invalid("email: endereço de e-mail inválido"))
    }
}

fn invite(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["email"])?;
    let email = email(map)?;
    let household = session.household().ok_or_else(|| invalid("sem família"))?;
    if household.members.iter().any(|m| m.email == email) {
        return Err(invalid(format!("{email} já faz parte da família")));
    }
    if household.invites.iter().any(|i| i.email == email) {
        return Err(invalid(format!("{email} já foi convidado")));
    }
    session.begin_write(
        Write::Rpc {
            function: "invite_member",
            args: json!({"p_email": email}),
        },
        AfterWrite::Household,
    )?;
    Ok(Value::Null)
}

fn cancel_invite(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id"])?;
    let id = params::uuid(map, "id")?;
    let known = session
        .household()
        .is_some_and(|h| h.invites.iter().any(|i| i.id == id));
    if !known {
        return Err(invalid("id: convite inexistente"));
    }
    session.begin_write(
        Write::Rpc {
            function: "cancel_invite",
            args: json!({"p_id": id.to_string()}),
        },
        AfterWrite::Household,
    )?;
    Ok(Value::Null)
}

fn remove(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["userId"])?;
    let user: Uuid = params::uuid(map, "userId")?;
    let role = session.household().and_then(|h| {
        h.members
            .iter()
            .find(|m| Uuid::parse_str(&m.user_id).is_ok_and(|id| id == user))
            .map(|m| m.role)
    });
    match role {
        None => return Err(invalid("userId: não faz parte da família")),
        Some(MemberRole::Owner) => return Err(invalid("o dono não sai da própria família")),
        Some(MemberRole::Member) => {}
    }
    session.begin_write(
        Write::Rpc {
            function: "remove_member",
            args: json!({"p_user": user.to_string()}),
        },
        AfterWrite::Household,
    )?;
    Ok(Value::Null)
}

fn accept(session: &mut Session, params: &Value) -> Result<Value, EngineError> {
    let map = params::object(params, &["id"])?;
    let id = params::uuid(map, "id")?;
    if !session.pending_invites().iter().any(|i| i.id == id) {
        return Err(invalid("id: convite inexistente"));
    }
    session.begin_write(
        Write::Rpc {
            function: "accept_invite",
            args: json!({"p_id": id.to_string()}),
        },
        AfterWrite::Household,
    )?;
    Ok(Value::Null)
}
