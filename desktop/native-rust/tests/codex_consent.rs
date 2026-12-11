use quotaops_native::codex_consent::{
    ConnectionStamp, ConsentError, PendingRead, QuotaObservation, SessionObservation,
    observe_session,
};
use quotaops_native::codex_quota::QuotaError;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const STAMP: ConnectionStamp = ConnectionStamp {
    connection: 1,
    generation: 1,
};
const REPLACED: ConnectionStamp = ConnectionStamp {
    connection: 2,
    generation: 1,
};
const CHANGED: ConnectionStamp = ConnectionStamp {
    connection: 1,
    generation: 2,
};
const NOW: i64 = 1_800_000_000;

fn reply(id: u64) -> Value {
    json!({"id":id,"result":{"activeSessionId":"login-a","sessions":[
        {"sessionId":"login-a","userId":"synthetic-user","isActive":true,
         "selectedWorkspaceAccountId":"synthetic-workspace","email":"unused@example.invalid",
         "workspaces":[{"accountId":"synthetic-workspace","canAccessWithSession":true}]}
    ]}})
}

fn parse(
    r: &Value,
    id: u64,
    stamp: ConnectionStamp,
    at: Instant,
) -> Result<SessionObservation, ConsentError> {
    observe_session(r.to_string().as_bytes(), id, stamp, at)
}
fn active(id: u64, stamp: ConnectionStamp, at: Instant) -> SessionObservation {
    parse(&reply(id), id, stamp, at).unwrap()
}

fn quota_body(workspace: &str) -> String {
    json!({"id":3,"result":{"accountId":workspace,"rateLimits":{
        "limitId":"codex","primary":{"usedPercent":31,"windowDurationMins":300,"resetsAt":NOW+1000},
        "secondary":{"usedPercent":54,"windowDurationMins":10080,"resetsAt":NOW+2000}
    }}})
    .to_string()
}

fn sample(body: &str, stamp: ConnectionStamp, at: Instant) -> QuotaObservation<'_> {
    QuotaObservation {
        bytes: body.as_bytes(),
        stamp,
        received: at,
        received_unix: NOW,
        now_unix: NOW,
    }
}

fn approved(now: Instant) -> PendingRead {
    active(1, STAMP, now)
        .approve_once(now)
        .unwrap()
        .begin(active(2, STAMP, now), 3)
        .unwrap()
}

#[test]
fn accepts_single_transaction_with_matching_openai_workspace_and_session() {
    let now = Instant::now();
    let result = approved(now)
        .finish(
            sample(&quota_body("synthetic-workspace"), STAMP, now),
            active(4, STAMP, now),
            STAMP,
            now,
        )
        .unwrap();
    assert_eq!(
        (31, 54),
        (result.five_hour.used_percent, result.weekly.used_percent)
    );
}

#[test]
fn refuses_prior_approval_after_switch_or_expiry() {
    let now = Instant::now();
    let later = now + Duration::from_secs(31);
    assert_eq!(
        active(1, STAMP, now).approve_once(later).err(),
        Some(ConsentError::Expired)
    );
    assert_eq!(
        active(1, STAMP, now)
            .approve_once(now)
            .unwrap()
            .begin(active(2, STAMP, later), 3)
            .err(),
        Some(ConsentError::Expired)
    );
    for stamp in [REPLACED, CHANGED] {
        assert_eq!(
            active(1, STAMP, now)
                .approve_once(now)
                .unwrap()
                .begin(active(2, stamp, now), 3)
                .err(),
            Some(ConsentError::IdentityChanged)
        );
    }
    let mut switched = reply(2);
    switched["result"]["sessions"][0]["userId"] = json!("synthetic-other-user");
    assert_eq!(
        active(1, STAMP, now)
            .approve_once(now)
            .unwrap()
            .begin(parse(&switched, 2, STAMP, now).unwrap(), 3)
            .err(),
        Some(ConsentError::IdentityChanged)
    );
}

#[test]
fn refuses_unmatched_workspace_replies_and_changes_even_after_quota() {
    let now = Instant::now();
    let q = quota_body("synthetic-workspace");
    for (reply_stamp, after_stamp, current) in [
        (REPLACED, STAMP, STAMP),
        (STAMP, CHANGED, CHANGED),
        (STAMP, STAMP, CHANGED),
    ] {
        assert_eq!(
            approved(now)
                .finish(
                    sample(&q, reply_stamp, now),
                    active(4, after_stamp, now),
                    current,
                    now
                )
                .err(),
            Some(ConsentError::IdentityChanged)
        );
    }
    assert_eq!(
        approved(now)
            .finish(
                sample(&quota_body("other-workspace"), STAMP, now),
                active(4, STAMP, now),
                STAMP,
                now
            )
            .err(),
        Some(ConsentError::Quota(QuotaError::WrongAccount))
    );
}

#[test]
fn refuses_duplicate_context_and_crossed_reply_sequence() {
    let now = Instant::now();
    let later = now + Duration::from_millis(1);
    let q = quota_body("synthetic-workspace");
    assert_eq!(
        approved(now)
            .finish(sample(&q, STAMP, now), active(2, STAMP, now), STAMP, now)
            .err(),
        Some(ConsentError::UnexpectedReply)
    );
    assert_eq!(
        approved(now)
            .finish(
                sample(&q, STAMP, later),
                active(4, STAMP, now),
                STAMP,
                later
            )
            .err(),
        Some(ConsentError::Expired)
    );
    assert_eq!(
        parse(&reply(4), 5, STAMP, now).err(),
        Some(ConsentError::UnexpectedReply)
    );
}

#[test]
fn refuses_unverified_stale_or_ambiguous_workspace_choices() {
    let now = Instant::now();
    let mut r = reply(1);
    r["result"]["sessions"][0]["workspaces"][0]["canAccessWithSession"] = Value::Null;
    assert_eq!(
        parse(&r, 1, STAMP, now).err(),
        Some(ConsentError::UnsupportedSession)
    );
    let mut r = reply(1);
    let sessions = r["result"]["sessions"].as_array_mut().unwrap();
    sessions.push(sessions[0].clone());
    assert_eq!(
        parse(&r, 1, STAMP, now).err(),
        Some(ConsentError::UnsupportedSession)
    );
    let mut r = reply(1);
    let spaces = r["result"]["sessions"][0]["workspaces"]
        .as_array_mut()
        .unwrap();
    spaces.push(spaces[0].clone());
    assert_eq!(
        parse(&r, 1, STAMP, now).err(),
        Some(ConsentError::UnsupportedSession)
    );
    assert_eq!(
        observe_session(&vec![b' '; 65537], 1, STAMP, now).err(),
        Some(ConsentError::UnexpectedReply)
    );
}
