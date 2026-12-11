use chrono::{DateTime, Utc};
use quotaops_native::{
    Account, Provider, Window,
    advisor::{Exclusion, Task, advise},
};

fn account(id: &str, windows: &[f64]) -> Account {
    Account {
        id: id.into(),
        label: id.into(),
        provider: Provider::OpenAi,
        plan: "Plus".into(),
        updated_at: "2026-12-11T08:00:00Z".into(),
        windows: windows
            .iter()
            .enumerate()
            .map(|(i, &used_percent)| Window {
                id: i.to_string(),
                label: i.to_string(),
                used_percent,
                reset_at: Some("2026-12-11T12:30:00Z".into()),
            })
            .collect(),
    }
}

fn now() -> DateTime<Utc> {
    "2026-12-11T12:00:00Z".parse().unwrap()
}

#[test]
fn task_requires_headroom_in_every_window_and_preserves_provider_scope() {
    let a = account("limited", &[1.0, 83.0]);
    let b = account("balanced", &[74.0, 60.0]);
    let mut other = account("different-provider", &[0.0, 0.0]);
    other.provider = Provider::Claude;
    let rows = [a, b, other];
    let result = advise(&rows, Provider::OpenAi, Task::Heavy, now());
    assert_eq!(result.recommended.unwrap().id, "balanced");
    assert_eq!(result.candidates.len(), 2);
    assert!(!result.candidates[1].fit);
    assert_eq!(result.upcoming_reset.unwrap().0.id, "limited");
}

#[test]
fn no_prediction_is_made_when_reset_is_due_or_unknown() {
    let mut due = account("due", &[99.0]);
    due.windows[0].reset_at = Some(now().to_rfc3339());
    let mut unknown = account("unknown", &[0.0]);
    unknown.windows[0].reset_at = None;
    let mut stale = account("stale", &[0.0]);
    stale.updated_at = "2026-12-09T08:00:00Z".into();
    let rows = [due, unknown, stale];
    let result = advise(&rows, Provider::OpenAi, Task::Quick, now());
    assert!(result.recommended.is_none() && result.upcoming_reset.is_none());
    assert_eq!(
        result
            .excluded
            .iter()
            .map(|(_, reason)| *reason)
            .collect::<Vec<_>>(),
        [
            Exclusion::ResetDue,
            Exclusion::UnknownReset,
            Exclusion::Stale
        ]
    );
}

#[test]
fn reset_hint_waits_for_last_limiting_window_and_does_not_make_it_fit() {
    let mut a = account("both", &[100.0, 98.0]);
    a.windows[0].reset_at = Some("2026-12-11T12:10:00Z".into());
    let rows = [a];
    let result = advise(&rows, Provider::OpenAi, Task::Heavy, now());
    assert!(result.recommended.is_none());
    assert_eq!(
        result.upcoming_reset.unwrap().1.to_rfc3339(),
        "2026-12-11T12:30:00+00:00"
    );
    assert_eq!(result.excluded[0].1, Exclusion::Exhausted);
}
