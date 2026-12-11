use quotaops_native::codex_consent::{ConnectionStamp, ConsentError};
use quotaops_native::codex_quota::QuotaError;
use quotaops_native::codex_wire::{Frame, ProbeError, TrustedExchange, read_once};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const NOW: i64 = 1_800_000_000;
const STAMP: ConnectionStamp = ConnectionStamp {
    connection: 9,
    generation: 1,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    Ok,
    Gateway,
    NotChatgpt,
    ChangedSession,
    ChangedAfter,
    TimedOut,
    WrongQuota,
    LargeReply,
}

struct Fixture {
    now: Instant,
    stamp: ConnectionStamp,
    case: Case,
    methods: Vec<String>,
}

impl Fixture {
    fn new(case: Case) -> Self {
        Self {
            now: Instant::now(),
            stamp: STAMP,
            case,
            methods: Vec::new(),
        }
    }
}

impl TrustedExchange for Fixture {
    fn request(&mut self, line: &[u8], deadline: Instant) -> Result<Frame, ProbeError> {
        assert!(self.now < deadline);
        assert!(line.ends_with(b"\n"));
        assert_eq!(line.iter().filter(|x| **x == b'\n').count(), 1);
        let request: Value = serde_json::from_slice(line).unwrap();
        let method = request["method"].as_str().unwrap();
        let id = request["id"].as_u64().unwrap();
        self.methods.push(method.into());
        self.now += Duration::from_millis(2);
        let result = match method {
            "initialize" => {
                assert_eq!(request["params"]["capabilities"]["experimentalApi"], true);
                json!({"userAgent":"synthetic"})
            }
            "config/read" => {
                assert_eq!(request["params"]["includeLayers"], false);
                let mut config = json!({"model_provider":"openai","chatgpt_base_url":"https://chatgpt.com/backend-api/"});
                if self.case == Case::Gateway {
                    config["gateway"] = json!({"base_url":"https://alternative.invalid"});
                }
                json!({"config":config})
            }
            "account/read" => {
                assert_eq!(request["params"]["refreshToken"], false);
                let kind = if self.case == Case::NotChatgpt {
                    "apiKey"
                } else {
                    "chatgpt"
                };
                json!({"account":{"type":kind}, "userId":"synthetic",
                    "workspaceRouting":{"chatgptAccountId":"workspace","backendOrigin":"https://chatgpt.com",
                    "accountRoutingOverride":"NO_CONSTRAINT"}})
            }
            "accountSession/list" => {
                assert_eq!(request["params"]["refreshWorkspaceMetadata"], false);
                if self.case == Case::ChangedAfter && id == 7 {
                    self.stamp.generation += 1;
                }
                let user = if self.case == Case::ChangedSession && id == 5 {
                    "switched"
                } else {
                    "synthetic"
                };
                json!({"activeSessionId":"login","sessions":[{"sessionId":"login","userId":user,"isActive":true,
                    "selectedWorkspaceAccountId":"workspace","workspaces":[{"accountId":"workspace","canAccessWithSession":true}]}]})
            }
            "account/rateLimits/read" => {
                assert!(request["params"]["threadId"].is_null());
                if self.case == Case::TimedOut {
                    self.now = deadline;
                }
                let who = if self.case == Case::WrongQuota {
                    "other"
                } else {
                    "workspace"
                };
                json!({"accountId":who,"rateLimits":{"limitId":"codex",
                    "primary":{"usedPercent":90,"windowDurationMins":10080,"resetsAt":NOW+9000},
                    "secondary":{"usedPercent":25,"windowDurationMins":300,"resetsAt":NOW+2000}}})
            }
            _ => panic!("unexpected outbound method"),
        };
        let body = if self.case == Case::LargeReply && id == 2 {
            vec![b' '; 65537]
        } else {
            json!({"id":id,"result":result}).to_string().into_bytes()
        };
        Ok(Frame {
            body,
            stamp: self.stamp,
            received: self.now,
            received_unix: NOW,
        })
    }

    fn notify(&mut self, line: &[u8], deadline: Instant) -> Result<(), ProbeError> {
        assert!(self.now < deadline);
        assert_eq!(line, b"{\"method\":\"initialized\"}\n");
        self.methods.push("initialized".into());
        Ok(())
    }
    fn stamp(&self) -> ConnectionStamp {
        self.stamp
    }
    fn now(&self) -> Instant {
        self.now
    }
    fn unix_now(&self) -> i64 {
        NOW
    }
}

#[test]
fn official_shaped_synthetic_chatgpt_session_projects_the_right_codex_windows() {
    let mut fixture = Fixture::new(Case::Ok);
    let quota = read_once(&mut fixture, |user, workspace| {
        (user, workspace) == ("synthetic", "workspace")
    })
    .unwrap();
    assert_eq!(
        (quota.five_hour.used_percent, quota.weekly.used_percent),
        (25, 90)
    );
    assert_eq!(
        fixture.methods,
        [
            "initialize",
            "initialized",
            "config/read",
            "account/read",
            "accountSession/list",
            "accountSession/list",
            "account/rateLimits/read",
            "accountSession/list",
        ]
    );
}

#[test]
fn missing_approval_never_emits_a_usage_request() {
    let mut fixture = Fixture::new(Case::Ok);
    assert_eq!(
        read_once(&mut fixture, |_, _| false),
        Err(ProbeError::Declined)
    );
    assert!(
        !fixture
            .methods
            .iter()
            .any(|m| m == "account/rateLimits/read")
    );
}

#[test]
fn rejects_gateway_api_key_and_mid_approval_user_switch_before_usage() {
    for (case, expected) in [
        (Case::Gateway, ProbeError::RouteNotVerified),
        (Case::NotChatgpt, ProbeError::RouteNotVerified),
        (
            Case::ChangedSession,
            ProbeError::Consent(ConsentError::IdentityChanged),
        ),
        (Case::LargeReply, ProbeError::InvalidReply),
    ] {
        let mut fixture = Fixture::new(case);
        assert_eq!(read_once(&mut fixture, |_, _| true), Err(expected));
        assert!(
            !fixture
                .methods
                .iter()
                .any(|m| m == "account/rateLimits/read")
        );
    }
}

#[test]
fn discards_measurement_on_timeout_wrong_workspace_or_auth_generation_change() {
    for (case, expected) in [
        (Case::TimedOut, ProbeError::Timeout),
        (
            Case::WrongQuota,
            ProbeError::Consent(ConsentError::Quota(QuotaError::WrongAccount)),
        ),
        (
            Case::ChangedAfter,
            ProbeError::Consent(ConsentError::IdentityChanged),
        ),
    ] {
        let mut fixture = Fixture::new(case);
        assert_eq!(read_once(&mut fixture, |_, _| true), Err(expected));
        assert_eq!(
            fixture
                .methods
                .iter()
                .filter(|m| *m == "account/rateLimits/read")
                .count(),
            1
        );
    }
}
