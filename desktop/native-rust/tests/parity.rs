use chrono::{DateTime, Utc};
use quotaops_native::{
    Account, Provider, State, Status, Window, WindowState, countdown, recommended, status,
    window_state,
};

const NOW: &str = "2027-01-02T12:00:00Z";
const FUTURE: &str = "2027-01-02T18:00:00Z";

fn account(id: &str, five: f64, week: f64) -> Account {
    Account {
        id: id.into(),
        label: format!("Test {id}"),
        provider: Provider::OpenAi,
        plan: "Plus".into(),
        updated_at: NOW.into(),
        windows: [("five-hour", five), ("weekly", week)]
            .into_iter()
            .map(|(id, used)| Window {
                id: id.into(),
                label: id.into(),
                used_percent: used,
                reset_at: Some(FUTURE.into()),
            })
            .collect(),
    }
}

fn now() -> DateTime<Utc> {
    NOW.parse().unwrap()
}

#[test]
fn status_precedence_matches_manual_dashboard() {
    let n = now();
    assert_eq!(status(&account("x", 30.0, 40.0), n), Status::Available);
    assert_eq!(status(&account("x", 84.95, 10.0), n), Status::Low);
    let mut x = account("x", 99.96, 20.0);
    assert_eq!(status(&x, n), Status::Low);
    x.windows[0].used_percent = 100.0;
    assert_eq!(status(&x, n), Status::Limited);
    x.windows[1].used_percent = 100.0;
    assert_eq!(status(&x, n), Status::Exhausted);
    x.windows[0].reset_at = None;
    x.windows[1].used_percent = 20.0;
    assert_eq!(status(&x, n), Status::NeedsSetup);
    x.windows[1].reset_at = Some(NOW.into());
    assert_eq!(status(&x, n), Status::RefreshRequired);
}

#[test]
fn past_full_five_hour_is_stale_not_weekly_and_never_optimistically_available() {
    let n = now();
    let mut row = account("x", 100.0, 42.0);
    row.windows[0].reset_at = Some(NOW.into());
    assert_eq!(
        window_state(&row.windows[0], n),
        WindowState::RefreshRequired
    );
    assert_eq!(window_state(&row.windows[1], n), WindowState::Available);
    assert_eq!(status(&row, n), Status::RefreshRequired);
    assert!(recommended(std::slice::from_ref(&row), n).is_none());
    row.windows[1].used_percent = 100.0;
    assert_eq!(window_state(&row.windows[1], n), WindowState::Exhausted);
    assert_eq!(status(&row, n), Status::Limited);
    row.windows[0].used_percent = 2.0;
    row.windows[0].reset_at = Some(FUTURE.into());
    assert_eq!(window_state(&row.windows[0], n), WindowState::Available);
    assert_eq!(status(&row, n), Status::Limited);
}

#[test]
fn recommendation_weights_weekly_and_excludes_stale_or_limited_accounts() {
    let mut stale = account("stale", 0.0, 0.0);
    stale.windows[0].reset_at = Some(NOW.into());
    let rows = [
        stale,
        account("full", 100.0, 0.0),
        account("first", 55.0, 5.0),
        account("second", 0.0, 60.0),
        account("tie", 55.0, 5.0),
    ];
    assert_eq!(recommended(&rows, now()).unwrap().id, "first");
    assert!(recommended(&rows[..2], now()).is_none());
}

#[test]
fn countdown_handles_offsets_and_ceil_minutes() {
    assert_eq!(countdown(Some("2027-01-02T14:00:01+02:00"), now()), "1m");
    assert_eq!(
        countdown(Some("2027-01-02T14:00:00+02:00"), now()),
        "Reset reached"
    );
    assert_eq!(countdown(Some(FUTURE), now()), "6h 0m");
    assert_eq!(countdown(None, now()), "Unknown reset");
}

#[test]
fn state_round_trip_and_failed_save_preserve_last_good_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state-v1.json");
    let mut state = State::default();
    assert_eq!(State::load(&path).unwrap(), state);
    state.accounts.push(account("x", 5.0, 10.0));
    state.save(&path).unwrap();
    assert_eq!(State::load(&path).unwrap(), state);
    state.dark = false;
    state.save(&path).unwrap();
    let saved = std::fs::read(&path).unwrap();
    state.accounts[0].windows[0].used_percent = f64::NAN;
    assert!(state.save(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), saved);
}

#[test]
fn manual_import_never_overwrites_or_imports_collector_rows_or_email() {
    let mut manual = serde_json::to_value(account("manual", 5.0, 10.0)).unwrap();
    manual["source"] = "manual".into();
    manual["email"] = "fixture@example.invalid".into();
    let mut collector = serde_json::to_value(account("collector", 5.0, 10.0)).unwrap();
    collector["source"] = "collector".into();
    let bytes = serde_json::to_vec(&[manual, collector]).unwrap();
    let mut state = State::default();
    assert_eq!(state.import_manual(&bytes).unwrap(), (1, 1));
    assert_eq!(state.import_manual(&bytes).unwrap(), (0, 2));
    assert_eq!(state.accounts.len(), 1);
    assert!(
        !serde_json::to_string(&state)
            .unwrap()
            .contains("@example.invalid")
    );
}

#[test]
fn invalid_import_is_transactional_and_corrupt_state_does_not_load() {
    let mut state = State::default();
    let mut bad = account("bad", 101.0, 0.0);
    let input = serde_json::to_vec(&[account("valid", 0.0, 0.0), bad.clone()]).unwrap();
    assert!(state.import_manual(&input).is_err());
    assert!(state.accounts.is_empty());
    assert!(
        state
            .import_manual(&vec![b' '; 2 * 1024 * 1024 + 1])
            .is_err()
    );
    bad.windows = vec![bad.windows[0].clone(); 33];
    state.accounts = vec![bad];
    assert!(state.validate().is_err());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state-v1.json");
    std::fs::write(&path, br#"{"version":2,"accounts":[],"dark":true}"#).unwrap();
    assert!(State::load(&path).is_err());
}

#[test]
fn countdown_redraws_only_at_a_visible_minute_boundary_or_reset() {
    use quotaops_native::next_countdown_update;
    use std::time::Duration;
    let mut row = account("x", 10.0, 20.0);
    row.windows[0].reset_at = Some("2027-01-02T12:01:07Z".into());
    row.windows[1].reset_at = Some("2027-01-02T12:00:02Z".into());
    assert_eq!(
        next_countdown_update(&[row.clone()], now()),
        Some(Duration::from_millis(2002))
    );
    row.windows[1].reset_at = Some(NOW.into());
    assert_eq!(
        next_countdown_update(&[row.clone()], now()),
        Some(Duration::from_millis(7002))
    );
    row.windows[0].reset_at = None;
    assert_eq!(next_countdown_update(&[row], now()), None);
}
