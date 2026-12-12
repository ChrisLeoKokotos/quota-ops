//! An allowlisted transaction over a *pre-trusted* app-server exchange.
//! The caller owns OS transport setup, provenance, egress, timeout enforcement
//! and notification-driven generation changes. No transport is installed here:
//! tests emulate the server, and the application never calls this module yet.

use crate::{
    codex_consent::{ConnectionStamp, ConsentError, QuotaObservation, observe_session},
    codex_quota::CodexQuota,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const MAX_BYTES: usize = 64 * 1024;
const TOTAL_TIME: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeError {
    Timeout,
    Transport,
    InvalidReply,
    RouteNotVerified,
    Declined,
    Consent(ConsentError),
}

impl From<ConsentError> for ProbeError {
    fn from(error: ConsentError) -> Self {
        Self::Consent(error)
    }
}

/// A reply from the trusted process supervisor, with locally measured times.
/// Do not propagate backend error strings, prompt text, or raw frames to the UI.
pub struct Frame {
    pub body: Vec<u8>,
    pub stamp: ConnectionStamp,
    pub received: Instant,
    pub received_unix: i64,
}

/// A future OS adapter must bound stdout before allocation, send only the
/// given frame, enforce the deadline on I/O and kill/drain on cancellation.
/// Returning a frame does not itself prove provenance or network isolation.
pub trait TrustedExchange {
    fn request(&mut self, line: &[u8], deadline: Instant) -> Result<Frame, ProbeError>;
    fn notify(&mut self, line: &[u8], deadline: Instant) -> Result<(), ProbeError>;
    fn stamp(&self) -> ConnectionStamp;
    fn now(&self) -> Instant;
    fn unix_now(&self) -> i64;
}

#[derive(Deserialize)]
struct Reply<T> {
    id: u64,
    result: Option<T>,
    #[serde(default, deserialize_with = "present")]
    error: bool,
    #[serde(default, deserialize_with = "present")]
    method: bool,
}

fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    serde::de::IgnoredAny::deserialize(d).map(|_| true)
}

#[derive(Deserialize)]
struct Initialization {
    #[serde(rename = "userAgent")]
    user_agent: String,
}

#[derive(Deserialize)]
struct ConfigRead {
    config: Config,
}

#[derive(Deserialize)]
struct Config {
    model_provider: Option<String>,
    chatgpt_base_url: Option<String>,
    openai_base_url: Option<String>,
    model_providers: Option<serde_json::Map<String, Value>>,
    gateway: Option<serde::de::IgnoredAny>,
}

impl Config {
    fn first_party_candidate(&self) -> bool {
        self.model_provider.as_deref() == Some("openai")
            && self.gateway.is_none()
            && self.model_providers.as_ref().is_none_or(|p| p.is_empty())
            && self.openai_base_url.is_none()
            && matches!(
                self.chatgpt_base_url.as_deref(),
                Some("https://chatgpt.com/backend-api" | "https://chatgpt.com/backend-api/")
            )
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountRead {
    account: Option<ProviderAccount>,
    user_id: Option<String>,
    workspace_routing: Option<WorkspaceRouting>,
}

#[derive(Deserialize)]
struct ProviderAccount {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkspaceRouting {
    chatgpt_account_id: String,
    backend_origin: String,
    account_routing_override: String,
}

fn parse<T: serde::de::DeserializeOwned>(frame: &Frame, id: u64) -> Result<T, ProbeError> {
    let reply: Reply<T> =
        serde_json::from_slice(&frame.body).map_err(|_| ProbeError::InvalidReply)?;
    if reply.id != id || reply.error || reply.method {
        return Err(ProbeError::InvalidReply);
    }
    reply.result.ok_or(ProbeError::InvalidReply)
}

fn send(
    wire: &mut impl TrustedExchange,
    stamp: ConnectionStamp,
    deadline: Instant,
    id: u64,
    method: &'static str,
    params: Value,
) -> Result<Frame, ProbeError> {
    let sent = wire.now();
    if sent >= deadline {
        return Err(ProbeError::Timeout);
    }
    if wire.stamp() != stamp {
        return Err(ProbeError::Consent(ConsentError::IdentityChanged));
    }
    let mut line = json!({"id": id, "method": method, "params": params}).to_string();
    line.push('\n');
    let frame = wire.request(line.as_bytes(), deadline)?;
    let now = wire.now();
    if now >= deadline || !(sent <= frame.received && frame.received <= now) {
        return Err(ProbeError::Timeout);
    }
    if wire.stamp() != stamp || frame.stamp != stamp {
        return Err(ProbeError::Consent(ConsentError::IdentityChanged));
    }
    if frame.body.len() > MAX_BYTES {
        return Err(ProbeError::InvalidReply);
    }
    Ok(frame)
}

/// The caller must only invoke an explicit user-initiated probe on a vetted,
/// pre-isolated official process; app-server can perform work at startup.
/// Configuration echoes and workspace routing checks below are defense in
/// depth, not proof of what executable was launched or where it can connect.
/// The confirmation callback borrows opaque IDs only for the current dialog.
pub fn read_once(
    wire: &mut impl TrustedExchange,
    confirm: impl FnOnce(&str, &str) -> bool,
) -> Result<CodexQuota, ProbeError> {
    let deadline = wire.now() + TOTAL_TIME;
    let stamp = wire.stamp();
    let init = send(
        wire,
        stamp,
        deadline,
        1,
        "initialize",
        json!({
            "clientInfo":{"name":"quotaops_native","version":"0.1.0"},
            "capabilities":{"experimentalApi":true}
        }),
    )?;
    let init: Initialization = parse(&init, 1)?;
    if init.user_agent.is_empty() || init.user_agent.len() > 512 {
        return Err(ProbeError::InvalidReply);
    }
    wire.notify(b"{\"method\":\"initialized\"}\n", deadline)?;

    let conf = send(
        wire,
        stamp,
        deadline,
        2,
        "config/read",
        json!({"includeLayers":false}),
    )?;
    let conf: ConfigRead = parse(&conf, 2)?;
    if !conf.config.first_party_candidate() {
        return Err(ProbeError::RouteNotVerified);
    }
    let account = send(
        wire,
        stamp,
        deadline,
        3,
        "account/read",
        json!({"refreshToken":false}),
    )?;
    let account: AccountRead = parse(&account, 3)?;
    let Some(route) = account.workspace_routing.filter(|r| {
        r.backend_origin == "https://chatgpt.com" && r.account_routing_override == "NO_CONSTRAINT"
    }) else {
        return Err(ProbeError::RouteNotVerified);
    };
    let Some(user) = account
        .user_id
        .filter(|_| account.account.is_some_and(|a| a.kind == "chatgpt"))
    else {
        return Err(ProbeError::RouteNotVerified);
    };

    let selected = send(
        wire,
        stamp,
        deadline,
        4,
        "accountSession/list",
        json!({"refreshWorkspaceMetadata":false}),
    )?;
    let selected = observe_session(&selected.body, 4, selected.stamp, selected.received)?;
    if !selected.matches_owner(&user, &route.chatgpt_account_id) {
        return Err(ProbeError::Consent(ConsentError::IdentityChanged));
    }
    if !confirm(&user, &route.chatgpt_account_id) {
        return Err(ProbeError::Declined);
    }
    let approval = selected.approve_once(wire.now())?;
    let check = send(
        wire,
        stamp,
        deadline,
        5,
        "accountSession/list",
        json!({"refreshWorkspaceMetadata":false}),
    )?;
    let pending = approval.begin(
        observe_session(&check.body, 5, check.stamp, check.received)?,
        6,
    )?;
    let quota = send(
        wire,
        stamp,
        deadline,
        6,
        "account/rateLimits/read",
        json!({"threadId":null}),
    )?;
    let after = send(
        wire,
        stamp,
        deadline,
        7,
        "accountSession/list",
        json!({"refreshWorkspaceMetadata":false}),
    )?;
    let after = observe_session(&after.body, 7, after.stamp, after.received)?;
    Ok(pending.finish(
        QuotaObservation {
            bytes: &quota.body,
            stamp: quota.stamp,
            received: quota.received,
            received_unix: quota.received_unix,
            now_unix: wire.unix_now(),
        },
        after,
        wire.stamp(),
        wire.now(),
    )?)
}
