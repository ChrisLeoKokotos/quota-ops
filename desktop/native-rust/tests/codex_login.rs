use quotaops_native::codex_consent::ConnectionStamp;
use quotaops_native::codex_login::{AddError, ApprovedAdd, PendingLogin};
use quotaops_native::codex_wire::Frame;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const STAMP: ConnectionStamp = ConnectionStamp {
    connection: 9,
    generation: 1,
};
const LOGIN: &str = "37ef0463-dc0d-432a-ab11-c323735a0d39";
const URL: &str = concat!(
    "https://auth.openai.com/oauth/authorize?response_type=code&client_id=synthetic-client",
    "&redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fauth%2Fcallback",
    "&state=synthetic-state-1234&code_challenge=synthetic-synthetic-synthetic-synthetic-challenge",
    "&code_challenge_method=S256"
);

fn owner() -> Value {
    json!({"sessionId":"existing","userId":"owner","selectedWorkspaceAccountId":"workspace","isActive":true})
}

fn secondary() -> Value {
    json!({"sessionId":"new-session","userId":"new-user","selectedWorkspaceAccountId":null,"isActive":false})
}

fn frame(now: Instant, body: Value) -> Frame {
    Frame {
        body: serde_json::to_vec(&body).unwrap(),
        stamp: STAMP,
        received: now,
        received_unix: 1_800_000_000,
    }
}

fn list(now: Instant, id: u64, supported: bool, sessions: Vec<Value>) -> Frame {
    frame(
        now,
        json!({"id":id,"result":{"supportsChatgptAccountSwitching":supported,
        "activeSessionId":"existing","sessions":sessions}}),
    )
}

fn start(at: Instant) -> ApprovedAdd {
    ApprovedAdd::from_snapshot(&list(at, 1, true, vec![owner()]), 1, 2, STAMP, at, true).unwrap()
}

fn prompt(at: Instant, url: &str) -> Frame {
    frame(at, json!({"id":2,"result":{"loginId":LOGIN,"authUrl":url}}))
}

fn pending(at: Instant) -> PendingLogin {
    let response = prompt(at, URL);
    let (pending, link) = start(at).accept(&response, at).unwrap();
    assert_eq!(link, URL);
    pending
}

fn completion(at: Instant, id: &str, success: bool) -> Frame {
    frame(
        at,
        json!({"method":"account/login/completed","params":{"loginId":id,"success":success,"error":null}}),
    )
}

#[test]
fn managed_browser_completion_only_accepts_a_distinct_inactive_added_login() {
    let at = Instant::now();
    assert_eq!(
        start(at).request(),
        json!({"id":2,"method":"accountSession/add","params":{}})
    );
    let verify = pending(at)
        .complete(&completion(at, LOGIN, true), at, 3)
        .unwrap();
    assert_eq!(
        verify.request(),
        json!({"id":3,"method":"accountSession/list","params":{"refreshWorkspaceMetadata":false}})
    );
    verify
        .verify(&list(at, 3, true, vec![owner(), secondary()]), at)
        .unwrap();
    for sessions in [
        vec![owner()],
        vec![owner(), owner()],
        vec![
            owner(),
            json!({"sessionId":"other","userId":"owner","isActive":false}),
        ],
        vec![
            owner(),
            json!({"sessionId":"new","userId":"another","isActive":true}),
        ],
    ] {
        let verify = pending(at)
            .complete(&completion(at, LOGIN, true), at, 3)
            .unwrap();
        assert_eq!(
            verify.verify(&list(at, 3, true, sessions), at),
            Err(AddError::Changed)
        );
    }
}

#[test]
fn requires_approval_and_never_uses_an_unverified_browser_destination() {
    let at = Instant::now();
    assert_eq!(
        ApprovedAdd::from_snapshot(&list(at, 1, true, vec![owner()]), 1, 2, STAMP, at, false).err(),
        Some(AddError::Declined)
    );
    assert_eq!(
        ApprovedAdd::from_snapshot(&list(at, 1, false, vec![owner()]), 1, 2, STAMP, at, true).err(),
        Some(AddError::Unsupported)
    );
    for url in [
        URL.replace("auth.openai.com", "auth.openai.com.invalid"),
        URL.replace("https://", "http://"),
        URL.replace("127.0.0.1", "localhost.invalid"),
        URL.replace("1455", "5000"),
        URL.replace("S256", "plain"),
        format!("{URL}#fragment"),
        format!("{URL}&state=duplicate-state-12345"),
        format!("{URL}&request_uri=https%3A%2F%2Fother.invalid"),
    ] {
        assert_eq!(
            start(at).accept(&prompt(at, &url), at).err(),
            Some(AddError::Invalid)
        );
    }
}

#[test]
fn rejects_stale_wrong_owner_or_wrong_event_and_cancels_only_its_own_login() {
    let at = Instant::now();
    let wrong = "b8495063-582a-4f75-b802-76a8fb13eb36";
    assert_eq!(
        pending(at)
            .complete(&completion(at, wrong, true), at, 3)
            .err(),
        Some(AddError::Invalid)
    );
    assert_eq!(
        pending(at)
            .complete(&completion(at, LOGIN, false), at, 3)
            .err(),
        Some(AddError::NotCompleted)
    );
    let expired = at + Duration::from_secs(180);
    assert_eq!(
        pending(at)
            .complete(&completion(expired, LOGIN, true), expired, 3)
            .err(),
        Some(AddError::Expired)
    );
    let mut response = list(at, 3, true, vec![owner(), secondary()]);
    response.stamp.generation += 1;
    let verify = pending(at)
        .complete(&completion(at, LOGIN, true), at, 3)
        .unwrap();
    assert_eq!(verify.verify(&response, at), Err(AddError::Changed));
    assert_eq!(
        pending(at).cancel(STAMP, 3),
        Ok(json!({"id":3,"method":"account/login/cancel","params":{"loginId":LOGIN}}))
    );
}

fn signed_out(at: Instant) -> Frame {
    frame(
        at,
        json!({"id":1,"result":{"account":null,"requiresOpenaiAuth":true}}),
    )
}

fn first(at: Instant) -> quotaops_native::codex_login::ApprovedFirst {
    use quotaops_native::codex_login::ApprovedFirst;
    ApprovedFirst::from_snapshot(&signed_out(at), 1, 2, STAMP, at, true).unwrap()
}

fn first_prompt(at: Instant, kind: &str) -> Frame {
    frame(
        at,
        json!({"id":2,"result":{"type":kind,"loginId":LOGIN,"authUrl":URL}}),
    )
}

fn checked_first(at: Instant) -> quotaops_native::codex_login::CheckFirst {
    first(at)
        .accept(&first_prompt(at, "chatgpt"), at)
        .unwrap()
        .0
        .complete(&completion(at, LOGIN, true), at, 3)
        .unwrap()
}

fn signed_in(at: Instant, origin: &str) -> Frame {
    let mut result = frame(
        at,
        json!({"id":3,"result":{"account":{"type":"chatgpt"},
        "requiresOpenaiAuth":true,"userId":"synthetic-user",
        "workspaceRouting":{"chatgptAccountId":"synthetic-workspace","backendOrigin":origin,
        "accountRoutingOverride":"NO_CONSTRAINT"}}}),
    );
    result.stamp.generation += 1;
    result
}

#[test]
fn first_sign_in_only_reports_success_from_a_fresh_scoped_account_read() {
    let at = Instant::now();
    assert_eq!(
        first(at).request(),
        json!({"id":2,"method":"account/login/start","params":{"type":"chatgpt"}})
    );
    let after = checked_first(at);
    assert_eq!(
        after.request(),
        json!({"id":3,"method":"account/read","params":{"refreshToken":false}})
    );
    after
        .verify(&signed_in(at, "https://chatgpt.com"), at)
        .unwrap();
    let mut stale = signed_in(at, "https://chatgpt.com");
    stale.stamp = STAMP;
    assert_eq!(checked_first(at).verify(&stale, at), Err(AddError::Changed));
    assert_eq!(
        checked_first(at).verify(&signed_in(at, "https://other.invalid"), at),
        Err(AddError::Changed)
    );

    let mut replaced = completion(at, LOGIN, true);
    replaced.stamp.generation += 2;
    let pending = first(at)
        .accept(&first_prompt(at, "chatgpt"), at)
        .unwrap()
        .0;
    assert_eq!(
        pending.complete(&replaced, at, 3).err(),
        Some(AddError::Changed)
    );
}

#[test]
fn first_sign_in_rejects_replacing_an_account_or_mixing_auth_methods() {
    use quotaops_native::codex_login::ApprovedFirst;
    let at = Instant::now();
    for account in [json!({"type":"apiKey"}), json!({"type":"chatgpt"})] {
        let existing = frame(
            at,
            json!({"id":1,"result":{"account":account,"requiresOpenaiAuth":true}}),
        );
        assert_eq!(
            ApprovedFirst::from_snapshot(&existing, 1, 2, STAMP, at, true).err(),
            Some(AddError::Unsupported)
        );
    }
    let missing = frame(at, json!({"id":1,"result":{"requiresOpenaiAuth":true}}));
    assert_eq!(
        ApprovedFirst::from_snapshot(&missing, 1, 2, STAMP, at, true).err(),
        Some(AddError::Invalid)
    );
    assert_eq!(
        ApprovedFirst::from_snapshot(&signed_out(at), 1, 2, STAMP, at, false).err(),
        Some(AddError::Declined)
    );
    assert_eq!(
        first(at)
            .accept(&first_prompt(at, "chatgptDeviceCode"), at)
            .err(),
        Some(AddError::Unsupported)
    );
    let pending = first(at)
        .accept(&first_prompt(at, "chatgpt"), at)
        .unwrap()
        .0;
    assert_eq!(
        pending.cancel(STAMP, 3),
        Ok(json!({"id":3,"method":"account/login/cancel","params":{"loginId":LOGIN}}))
    );
}
