//! Strict projection of the official Codex app-server quota response. No I/O.
//! See openai/codex codex-rs/app-server-protocol/src/protocol/v2/account.rs.

use serde::Deserialize;

const MAX_RESPONSE: usize = 64 * 1024;
const MAX_TTL_SECS: i64 = 120;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum QuotaError {
    InvalidResponse,
    WrongAccount,
    Stale,
    UnsupportedQuota,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct QuotaWindow {
    pub used_percent: u8,
    pub duration_minutes: u32,
    pub resets_at: i64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CodexQuota {
    pub five_hour: QuotaWindow,
    pub weekly: QuotaWindow,
    // These are independent authoritative signals. In particular None is
    // unknown; it must never be treated as allowed or not reached.
    pub ordinary_usage_allowed: Option<bool>,
    pub spend_control_reached: Option<bool>,
}

#[derive(Deserialize)]
struct Reply<'a> {
    id: u64,
    #[serde(borrow)]
    result: Option<ResultBody<'a>>,
    // Even a present null error conflicts with a successful response.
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
struct ResultBody<'a> {
    #[serde(borrow)]
    account_id: Option<&'a str>,
    ordinary_usage_allowed: Option<bool>,
    #[serde(borrow)]
    rate_limits: Option<Bucket<'a>>,
    #[serde(borrow)]
    rate_limits_by_limit_id: Option<Buckets<'a>>,
}

#[derive(Deserialize)]
struct Buckets<'a> {
    // Parse only the known key, ignore all other models without allocating
    // entries or showing backend-supplied strings. Duplicate codex keys fail.
    #[serde(borrow)]
    codex: Option<Bucket<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bucket<'a> {
    #[serde(borrow)]
    limit_id: Option<&'a str>,
    primary: Option<RawWindow>,
    secondary: Option<RawWindow>,
    spend_control_reached: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawWindow {
    used_percent: u8,
    window_duration_mins: u32,
    resets_at: i64,
}

impl RawWindow {
    fn project(self, now: i64) -> Result<QuotaWindow, QuotaError> {
        if self.used_percent > 100 || !(1..=31 * 24 * 60).contains(&self.window_duration_mins) {
            return Err(QuotaError::UnsupportedQuota);
        }
        let remaining = self.resets_at.saturating_sub(now);
        if remaining <= 0 {
            return Err(QuotaError::Stale);
        }
        if remaining > 60 * i64::from(self.window_duration_mins) {
            return Err(QuotaError::UnsupportedQuota);
        }
        Ok(QuotaWindow {
            used_percent: self.used_percent,
            duration_minutes: self.window_duration_mins,
            resets_at: self.resets_at,
        })
    }
}

/// Validates one correlated, recent reply for an independently established
/// account identity. Callers must also bind the request to their trusted
/// connection and obtain receive time locally, not from response JSON.
/// The returned measurement is not a recommendation or proof of recovery.
pub fn project_codex_quota(
    response: &[u8],
    request_id: u64,
    expected_account_id: &str,
    received_at: i64,
    now: i64,
) -> Result<CodexQuota, QuotaError> {
    if response.len() > MAX_RESPONSE {
        return Err(QuotaError::InvalidResponse);
    }
    if received_at <= 0 || !(0..=MAX_TTL_SECS).contains(&now.saturating_sub(received_at)) {
        return Err(QuotaError::Stale);
    }
    let reply: Reply<'_> =
        serde_json::from_slice(response).map_err(|_| QuotaError::InvalidResponse)?;
    if reply.id != request_id || reply.error || reply.method {
        return Err(QuotaError::InvalidResponse);
    }
    let body = reply.result.ok_or(QuotaError::InvalidResponse)?;
    if expected_account_id.is_empty() || body.account_id != Some(expected_account_id) {
        return Err(QuotaError::WrongAccount);
    }
    let bucket = match body.rate_limits_by_limit_id {
        Some(by_id) => by_id.codex,
        None => body.rate_limits,
    }
    .filter(|bucket| bucket.limit_id == Some("codex"))
    .ok_or(QuotaError::UnsupportedQuota)?;
    let primary = bucket
        .primary
        .ok_or(QuotaError::UnsupportedQuota)?
        .project(now)?;
    let secondary = bucket
        .secondary
        .ok_or(QuotaError::UnsupportedQuota)?
        .project(now)?;
    let (five_hour, weekly) = match (primary.duration_minutes, secondary.duration_minutes) {
        (300, 10_080) => (primary, secondary),
        (10_080, 300) => (secondary, primary),
        _ => return Err(QuotaError::UnsupportedQuota),
    };
    Ok(CodexQuota {
        five_hour,
        weekly,
        ordinary_usage_allowed: body.ordinary_usage_allowed,
        spend_control_reached: bucket.spend_control_reached,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const NOW: i64 = 1_800_000_000;
    fn bucket() -> Value {
        json!({
            "limitId":"codex",
            "primary":{"usedPercent":38,"windowDurationMins":300,"resetsAt":NOW+1000},
            "secondary":{"usedPercent":69,"windowDurationMins":10080,"resetsAt":NOW+5000},
            "spendControlReached":true,
        })
    }

    fn reply() -> Value {
        json!({"id":2,"result":{
            "accountId":"synthetic-account",
            "ordinaryUsageAllowed":false,
            "rateLimits":bucket(),
        }})
    }

    fn project(reply: &Value) -> Result<CodexQuota, QuotaError> {
        project_codex_quota(
            &reply.to_string().into_bytes(),
            2,
            "synthetic-account",
            NOW,
            NOW,
        )
    }

    #[test]
    fn selects_only_codex_and_preserves_authoritative_flags() {
        let mut r = reply();
        r["result"]["rateLimitsByLimitId"] = json!({"codex":bucket(),"other":{"ignored":[12]}});
        r["result"]["rateLimits"]["primary"]["usedPercent"] = json!(99);
        let q = project(&r).unwrap();
        assert_eq!((q.five_hour.used_percent, q.weekly.used_percent), (38, 69));
        assert_eq!(q.ordinary_usage_allowed, Some(false));
        assert_eq!(q.spend_control_reached, Some(true));

        r["result"]["rateLimitsByLimitId"] = json!({"other":bucket()});
        assert_eq!(project(&r), Err(QuotaError::UnsupportedQuota));
    }

    #[test]
    fn assigns_windows_by_duration_even_when_provider_order_is_reversed() {
        let mut r = reply();
        let bucket = &mut r["result"]["rateLimits"];
        let first = bucket["primary"].take();
        bucket["primary"] = bucket["secondary"].take();
        bucket["secondary"] = first;
        let q = project(&r).unwrap();
        assert_eq!((q.five_hour.used_percent, q.weekly.used_percent), (38, 69));

        r["result"]["rateLimits"]["secondary"]["windowDurationMins"] = json!(360);
        assert_eq!(project(&r), Err(QuotaError::UnsupportedQuota));
    }

    #[test]
    fn legacy_explicit_codex_keeps_unknown_flags_unknown() {
        let mut r = reply();
        r["result"]["ordinaryUsageAllowed"] = Value::Null;
        r["result"]["rateLimits"]["spendControlReached"] = Value::Null;
        let q = project(&r).unwrap();
        assert_eq!(q.ordinary_usage_allowed, None);
        assert_eq!(q.spend_control_reached, None);
        r["result"]["rateLimits"]["limitId"] = Value::Null;
        assert_eq!(project(&r), Err(QuotaError::UnsupportedQuota));
    }

    #[test]
    fn rejects_wrong_missing_account_and_uncorrelated_or_conflicting_messages() {
        let mut r = reply();
        for bad in [Value::Null, json!("different-account")] {
            r["result"]["accountId"] = bad;
            assert_eq!(project(&r), Err(QuotaError::WrongAccount));
        }
        for (field, bad) in [
            ("id", json!(6)),
            ("error", Value::Null),
            ("method", json!("unrelated")),
        ] {
            let mut r = reply();
            r[field] = bad;
            assert_eq!(project(&r), Err(QuotaError::InvalidResponse));
        }
    }

    #[test]
    fn rejects_expired_future_and_incomplete_windows() {
        let mut r = reply();
        r["result"]["rateLimits"]["primary"]["resetsAt"] = json!(NOW);
        assert_eq!(project(&r), Err(QuotaError::Stale));
        r["result"]["rateLimits"]["primary"]["resetsAt"] = json!(NOW + 19000);
        assert_eq!(project(&r), Err(QuotaError::UnsupportedQuota));
        let mut r = reply();
        r["result"]["rateLimits"]["secondary"] = Value::Null;
        assert_eq!(project(&r), Err(QuotaError::UnsupportedQuota));
        let input = reply().to_string();
        for received in [NOW - 121, NOW + 1] {
            assert_eq!(
                project_codex_quota(input.as_bytes(), 2, "synthetic-account", received, NOW),
                Err(QuotaError::Stale)
            );
        }
    }

    #[test]
    fn rejects_out_of_range_percent_oversize_and_duplicate_fields() {
        let mut r = reply();
        r["result"]["rateLimits"]["primary"]["usedPercent"] = json!(101);
        assert_eq!(project(&r), Err(QuotaError::UnsupportedQuota));
        let oversized = vec![b' '; MAX_RESPONSE + 1];
        assert_eq!(
            project_codex_quota(&oversized, 2, "synthetic-account", NOW, NOW),
            Err(QuotaError::InvalidResponse)
        );
        let dup = format!(r#"{{"id":2,"id":2,"result":{}}}"#, reply()["result"]);
        assert_eq!(
            project_codex_quota(dup.as_bytes(), 2, "synthetic-account", NOW, NOW),
            Err(QuotaError::InvalidResponse)
        );
    }
}
