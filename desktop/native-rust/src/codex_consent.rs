//! Single-use, memory-only approval and identity checks for a future Codex
//! connector. This module has no socket, subprocess, login, config or file I/O.

use crate::codex_quota::{CodexQuota, QuotaError, project_codex_quota};
use serde::Deserialize;
use std::time::{Duration, Instant};

const MAX_RESPONSE: usize = 64 * 1024;
const MAX_IDS: usize = 32;
const MAX_AGE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsentError {
    UnsupportedSession,
    IdentityChanged,
    Expired,
    UnexpectedReply,
    Quota(QuotaError),
}

/// Set by the trusted transport, not deserialized from provider messages.
/// Allocate a fresh connection ID for each process/connection and advance the
/// generation on *any* auth, workspace, or provider/config change. Discard
/// in-flight results if monitoring these transitions cannot be guaranteed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ConnectionStamp {
    pub connection: u64,
    pub generation: u64,
}

pub struct SessionObservation {
    request_id: u64,
    stamp: ConnectionStamp,
    received: Instant,
    identity: Identity,
}

#[derive(PartialEq, Eq)]
struct Identity {
    session_id: String,
    workspace_id: String,
    user_id: String,
}

#[derive(Deserialize)]
struct Reply<'a> {
    id: u64,
    #[serde(borrow)]
    result: Option<List<'a>>,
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
struct List<'a> {
    #[serde(borrow)]
    active_session_id: Option<&'a str>,
    #[serde(borrow)]
    sessions: Vec<Session<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Session<'a> {
    session_id: &'a str,
    #[serde(borrow)]
    user_id: Option<&'a str>,
    #[serde(borrow)]
    selected_workspace_account_id: Option<&'a str>,
    is_active: bool,
    #[serde(borrow)]
    workspaces: Vec<Workspace<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Workspace<'a> {
    account_id: &'a str,
    #[serde(default)]
    is_deactivated: bool,
    can_access_with_session: Option<bool>,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 160 && id.bytes().all(|b| b.is_ascii_graphic())
}

/// Parse a correlated official `accountSession/list` reply. Only retain opaque
/// account/user/session identifiers, never names, email, URLs, or raw replies.
/// Deprecated or partial identities are not offered as verified selections.
pub fn observe_session(
    bytes: &[u8],
    request_id: u64,
    stamp: ConnectionStamp,
    received: Instant,
) -> Result<SessionObservation, ConsentError> {
    if bytes.len() > MAX_RESPONSE {
        return Err(ConsentError::UnexpectedReply);
    }
    let reply: Reply<'_> =
        serde_json::from_slice(bytes).map_err(|_| ConsentError::UnexpectedReply)?;
    if reply.id != request_id || reply.error || reply.method {
        return Err(ConsentError::UnexpectedReply);
    }
    let list = reply.result.ok_or(ConsentError::UnexpectedReply)?;
    let id = list
        .active_session_id
        .filter(|s| valid_id(s))
        .ok_or(ConsentError::UnsupportedSession)?;
    if list.sessions.len() > MAX_IDS {
        return Err(ConsentError::UnsupportedSession);
    }
    let mut matching = list.sessions.iter().filter(|s| s.session_id == id);
    let active = matching.next().ok_or(ConsentError::UnsupportedSession)?;
    if !active.is_active
        || matching.next().is_some()
        || list.sessions.iter().filter(|s| s.is_active).count() != 1
        || active.workspaces.len() > MAX_IDS
    {
        return Err(ConsentError::UnsupportedSession);
    }
    let user_id = active
        .user_id
        .filter(|s| valid_id(s))
        .ok_or(ConsentError::UnsupportedSession)?;
    let workspace_id = active
        .selected_workspace_account_id
        .filter(|s| valid_id(s))
        .ok_or(ConsentError::UnsupportedSession)?;
    let mut workspace = active
        .workspaces
        .iter()
        .filter(|w| w.account_id == workspace_id);
    if !workspace
        .next()
        .is_some_and(|w| !w.is_deactivated && w.can_access_with_session == Some(true))
        || workspace.next().is_some()
    {
        return Err(ConsentError::UnsupportedSession);
    }
    Ok(SessionObservation {
        request_id,
        stamp,
        received,
        identity: Identity {
            session_id: id.into(),
            workspace_id: workspace_id.into(),
            user_id: user_id.into(),
        },
    })
}

pub struct ReadOnce {
    selected: SessionObservation,
    approved: Instant,
}

pub struct PendingRead {
    approval: ReadOnce,
    checked: SessionObservation,
    quota_id: u64,
}

fn recent(start: Instant, end: Instant) -> bool {
    end.checked_duration_since(start)
        .is_some_and(|age| age <= MAX_AGE)
}

impl SessionObservation {
    pub(crate) fn matches_owner(&self, user: &str, workspace: &str) -> bool {
        self.identity.user_id == user && self.identity.workspace_id == workspace
    }

    /// Call only from the explicit "read once" event for this displayed
    /// selection, never from timers, startup, selection changes, or retries.
    pub fn approve_once(self, now: Instant) -> Result<ReadOnce, ConsentError> {
        if !recent(self.received, now) {
            return Err(ConsentError::Expired);
        }
        Ok(ReadOnce {
            selected: self,
            approved: now,
        })
    }
}

impl ReadOnce {
    /// Check a fresh identity again on the selected connection before sending
    /// the quota request. Consumes the approval, even on failure. This does
    /// not verify the real API route: the adapter must independently ensure
    /// the installed process and configuration are trusted and first-party.
    pub fn begin(
        self,
        before: SessionObservation,
        quota_id: u64,
    ) -> Result<PendingRead, ConsentError> {
        if !recent(self.approved, before.received) {
            return Err(ConsentError::Expired);
        }
        if before.request_id == self.selected.request_id
            || quota_id == before.request_id
            || quota_id == self.selected.request_id
        {
            return Err(ConsentError::UnexpectedReply);
        }
        if before.identity != self.selected.identity || before.stamp != self.selected.stamp {
            return Err(ConsentError::IdentityChanged);
        }
        Ok(PendingRead {
            approval: self,
            checked: before,
            quota_id,
        })
    }
}

/// Times from the trusted process supervisor: monotonic receipt for sequence
/// and expiry; Unix wall time for the validated provider reset deadlines.
pub struct QuotaObservation<'a> {
    pub bytes: &'a [u8],
    pub stamp: ConnectionStamp,
    pub received: Instant,
    pub received_unix: i64,
    pub now_unix: i64,
}

impl PendingRead {
    pub fn finish(
        self,
        quota: QuotaObservation<'_>,
        after: SessionObservation,
        current: ConnectionStamp,
        now: Instant,
    ) -> Result<CodexQuota, ConsentError> {
        if !(recent(self.approval.approved, now)
            && self.checked.received <= quota.received
            && quota.received <= after.received
            && after.received <= now)
        {
            return Err(ConsentError::Expired);
        }
        if [
            self.checked.request_id,
            self.approval.selected.request_id,
            self.quota_id,
        ]
        .contains(&after.request_id)
        {
            return Err(ConsentError::UnexpectedReply);
        }
        if after.identity != self.checked.identity
            || after.stamp != self.checked.stamp
            || quota.stamp != self.checked.stamp
            || current != self.checked.stamp
        {
            return Err(ConsentError::IdentityChanged);
        }
        project_codex_quota(
            quota.bytes,
            self.quota_id,
            &self.checked.identity.workspace_id,
            quota.received_unix,
            quota.now_unix,
        )
        .map_err(ConsentError::Quota)
    }
}
