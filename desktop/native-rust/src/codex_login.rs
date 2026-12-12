//! Offline contract for adding a second Codex-managed ChatGPT login.
//! This does not start a process, open a browser, handle OAuth credentials,
//! select the new login, or enable quota reads. A future caller must vet and
//! isolate the official server before launch and verify managed auth first.

use crate::{codex_consent::ConnectionStamp, codex_wire::Frame};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use uuid::Uuid;

const CAP: usize = 64 * 1024;
const FRESH: Duration = Duration::from_secs(10);
const LOGIN_TIME: Duration = Duration::from_secs(180);
const AUTHORIZATION: &str = "https://auth.openai.com/oauth/authorize?";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddError {
    Declined,
    Invalid,
    Unsupported,
    Changed,
    Expired,
    NotCompleted,
}

#[derive(Deserialize)]
struct Reply<T> {
    id: u64,
    result: T,
    #[serde(default, deserialize_with = "present")]
    error: bool,
    #[serde(default, deserialize_with = "present")]
    method: bool,
}

fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    serde::de::IgnoredAny::deserialize(d).map(|_| true)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sessions {
    #[serde(default)]
    supports_chatgpt_account_switching: bool,
    active_session_id: Option<String>,
    sessions: Vec<Session>,
}

// Ignore email, display names, images and credentials rather than deserializing them.
#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Session {
    session_id: String,
    user_id: Option<String>,
    selected_workspace_account_id: Option<String>,
    is_active: bool,
}

impl Session {
    fn valid(&self) -> bool {
        opaque(&self.session_id)
            && self.user_id.as_deref().is_some_and(opaque)
            && self
                .selected_workspace_account_id
                .as_deref()
                .is_none_or(opaque)
    }
}

fn opaque(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 240
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn first_party_url(url: &str) -> bool {
    let Some(query) = url.strip_prefix(AUTHORIZATION) else {
        return false;
    };
    if !(1..=4096).contains(&query.len())
        || !query
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.~%=&+/:".contains(&b))
    {
        return false;
    }
    let mut params = std::collections::BTreeMap::new();
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            return false;
        };
        if !matches!(
            key,
            "response_type"
                | "client_id"
                | "redirect_uri"
                | "scope"
                | "state"
                | "code_challenge"
                | "code_challenge_method"
                | "id_token_add_organizations"
                | "codex_cli_simplified_flow"
                | "originator"
                | "allowed_workspace_id"
        ) || value.is_empty()
            || params.insert(key, value).is_some()
        {
            return false;
        }
    }
    let field = |key| params.get(key).copied();
    field("response_type") == Some("code")
        && field("code_challenge_method") == Some("S256")
        && field("client_id").is_some_and(opaque)
        && field("state").is_some_and(|value| opaque(value) && value.len() >= 16)
        && field("code_challenge")
            .is_some_and(|value| opaque(value) && (43..=128).contains(&value.len()))
        && matches!(
            field("redirect_uri"),
            Some(
                "http%3A%2F%2F127.0.0.1%3A1455%2Fauth%2Fcallback"
                    | "http%3A%2F%2F127.0.0.1%3A1457%2Fauth%2Fcallback"
            )
        )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddReply<'a> {
    login_id: &'a str,
    auth_url: &'a str,
}

#[derive(Deserialize)]
struct Event<'a> {
    method: &'a str,
    params: Completion<'a>,
    #[serde(default, deserialize_with = "present")]
    id: bool,
    #[serde(default, deserialize_with = "present")]
    result: bool,
    #[serde(default, deserialize_with = "present")]
    error: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Completion<'a> {
    login_id: Option<&'a str>,
    success: bool,
    error: Option<serde::de::IgnoredAny>,
}

fn reply<'de, T: Deserialize<'de>>(frame: &'de Frame, id: u64) -> Result<T, AddError> {
    if frame.body.len() > CAP {
        return Err(AddError::Invalid);
    }
    let parsed: Reply<T> = serde_json::from_slice(&frame.body).map_err(|_| AddError::Invalid)?;
    if parsed.id != id || parsed.error || parsed.method {
        return Err(AddError::Invalid);
    }
    Ok(parsed.result)
}

fn check(
    frame: &Frame,
    stamp: ConnectionStamp,
    since: Instant,
    now: Instant,
) -> Result<(), AddError> {
    if frame.stamp != stamp {
        return Err(AddError::Changed);
    }
    if frame.received < since || frame.received > now || now.duration_since(frame.received) >= FRESH
    {
        return Err(AddError::Expired);
    }
    Ok(())
}

pub struct ApprovedAdd {
    stamp: ConnectionStamp,
    owner: Session,
    start_id: u64,
    started: Instant,
}

impl ApprovedAdd {
    /// The caller attests that the snapshot came from the approved, first-party,
    /// managed account on the same connection. Never pass a browser-derived identity.
    pub fn from_snapshot(
        frame: &Frame,
        list_id: u64,
        start_id: u64,
        stamp: ConnectionStamp,
        now: Instant,
        approved: bool,
    ) -> Result<Self, AddError> {
        if !approved {
            return Err(AddError::Declined);
        }
        check(frame, stamp, frame.received, now)?;
        if start_id <= list_id {
            return Err(AddError::Invalid);
        }
        let mut list: Sessions = reply(frame, list_id)?;
        if !list.supports_chatgpt_account_switching || list.sessions.len() != 1 {
            return Err(AddError::Unsupported);
        }
        let owner = list.sessions.pop().ok_or(AddError::Invalid)?;
        if !owner.valid()
            || !owner.is_active
            || owner.selected_workspace_account_id.is_none()
            || list.active_session_id.as_ref() != Some(&owner.session_id)
        {
            return Err(AddError::Changed);
        }
        Ok(Self {
            stamp,
            owner,
            start_id,
            started: now,
        })
    }

    /// The request explicitly leaves the current account active.
    pub fn request(&self) -> Value {
        json!({"id":self.start_id,"method":"accountSession/add","params":{}})
    }

    pub fn accept<'a>(
        self,
        frame: &'a Frame,
        now: Instant,
    ) -> Result<(PendingLogin, &'a str), AddError> {
        check(frame, self.stamp, self.started, now)?;
        if now.duration_since(self.started) >= FRESH {
            return Err(AddError::Expired);
        }
        let response: AddReply<'a> = reply(frame, self.start_id)?;
        let login = Uuid::parse_str(response.login_id).map_err(|_| AddError::Invalid)?;
        if !first_party_url(response.auth_url) {
            return Err(AddError::Invalid);
        }
        // The URL is leased to the caller, not stored in transaction state
        // or produced by a public runtime entry point.
        let deadline = self.started + LOGIN_TIME;
        Ok((
            PendingLogin {
                approved: self,
                login,
                deadline,
                accepted: frame.received,
            },
            response.auth_url,
        ))
    }
}

pub struct PendingLogin {
    approved: ApprovedAdd,
    login: Uuid,
    deadline: Instant,
    accepted: Instant,
}

impl PendingLogin {
    pub fn cancel(self, stamp: ConnectionStamp, id: u64) -> Result<Value, AddError> {
        if stamp != self.approved.stamp {
            return Err(AddError::Changed);
        }
        if id <= self.approved.start_id {
            return Err(AddError::Invalid);
        }
        Ok(
            json!({"id":id,"method":"account/login/cancel","params":{"loginId":self.login.to_string()}}),
        )
    }

    /// A matching completion grants only a fresh list read, not account access.
    pub fn complete(
        self,
        frame: &Frame,
        now: Instant,
        list_id: u64,
    ) -> Result<CheckAdded, AddError> {
        check(frame, self.approved.stamp, self.accepted, now)?;
        if now >= self.deadline {
            return Err(AddError::Expired);
        }
        if frame.body.len() > CAP || list_id <= self.approved.start_id {
            return Err(AddError::Invalid);
        }
        let event: Event<'_> =
            serde_json::from_slice(&frame.body).map_err(|_| AddError::Invalid)?;
        if event.method != "account/login/completed"
            || event.id
            || event.result
            || event.error
            || event
                .params
                .login_id
                .and_then(|id| Uuid::parse_str(id).ok())
                != Some(self.login)
        {
            return Err(AddError::Invalid);
        }
        if !event.params.success || event.params.error.is_some() {
            return Err(AddError::NotCompleted);
        }
        Ok(CheckAdded {
            approved: self.approved,
            list_id,
            completed: frame.received,
        })
    }
}

pub struct CheckAdded {
    approved: ApprovedAdd,
    list_id: u64,
    completed: Instant,
}

impl CheckAdded {
    pub fn request(&self) -> Value {
        json!({"id":self.list_id,"method":"accountSession/list","params":{"refreshWorkspaceMetadata":false}})
    }

    /// Return success only if exactly one distinct inactive login was added.
    /// No identity or account value is sent to the UI by this contract.
    pub fn verify(self, frame: &Frame, now: Instant) -> Result<(), AddError> {
        check(frame, self.approved.stamp, self.completed, now)?;
        if now.duration_since(self.completed) >= FRESH {
            return Err(AddError::Expired);
        }
        let list: Sessions = reply(frame, self.list_id)?;
        let original = &self.approved.owner;
        if !list.supports_chatgpt_account_switching
            || list.active_session_id.as_ref() != Some(&original.session_id)
            || list.sessions.len() != 2
            || !list.sessions.contains(original)
        {
            return Err(AddError::Changed);
        }
        if !list.sessions.iter().any(|session| {
            session.valid()
                && !session.is_active
                && session.session_id != original.session_id
                && session.user_id != original.user_id
        }) {
            return Err(AddError::Changed);
        }
        Ok(())
    }
}
