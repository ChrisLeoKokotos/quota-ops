use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ACCOUNTS: usize = 200;
pub const MAX_WINDOWS: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Claude,
    OpenAi,
    Google,
}

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::OpenAi => "OpenAI",
            Self::Google => "Google",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub id: String,
    pub label: String,
    pub used_percent: f64,
    pub reset_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub label: String,
    pub provider: Provider,
    pub plan: String,
    pub windows: Vec<Window>,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    version: u8,
    pub accounts: Vec<Account>,
    pub dark: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: 1,
            accounts: vec![],
            dark: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Available,
    Low,
    Limited,
    Exhausted,
    NeedsSetup,
    RefreshRequired,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Available => "Available",
            Self::Low => "Low capacity",
            Self::Limited => "Limited",
            Self::Exhausted => "At limit",
            Self::NeedsSetup => "Needs setup",
            Self::RefreshRequired => "Refresh required",
        }
    }
}

pub fn reset_time(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value).ok().map(|t| t.to_utc())
}

fn rounded(percent: f64) -> f64 {
    (percent * 10.0).round() / 10.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowState {
    Available,
    Low,
    Exhausted,
    RefreshRequired,
    Unknown,
}

/// A due reset invalidates the last reading before evaluating its percentage.
/// It does not imply the provider has reset or that capacity is available.
pub fn window_state(window: &Window, now: DateTime<Utc>) -> WindowState {
    let Some(reset) = window.reset_at.as_deref().and_then(reset_time) else {
        return WindowState::Unknown;
    };
    if !(0.0..=100.0).contains(&window.used_percent) {
        return WindowState::Unknown;
    }
    if reset <= now {
        WindowState::RefreshRequired
    } else if window.used_percent >= 100.0 {
        WindowState::Exhausted
    } else if rounded(window.used_percent) >= 85.0 {
        WindowState::Low
    } else {
        WindowState::Available
    }
}

pub fn status(account: &Account, now: DateTime<Utc>) -> Status {
    let mut exhausted = 0;
    let (mut stale, mut unknown, mut low) = (false, false, false);
    for window in &account.windows {
        match window_state(window, now) {
            WindowState::Exhausted => exhausted += 1,
            WindowState::RefreshRequired => stale = true,
            WindowState::Unknown => unknown = true,
            WindowState::Low => low = true,
            WindowState::Available => {}
        }
    }
    if account.windows.is_empty() {
        Status::NeedsSetup
    } else if exhausted == account.windows.len() {
        Status::Exhausted
    } else if exhausted != 0 {
        Status::Limited
    } else if stale {
        Status::RefreshRequired
    } else if unknown {
        Status::NeedsSetup
    } else if low {
        Status::Low
    } else {
        Status::Available
    }
}

pub fn recommended(accounts: &[Account], now: DateTime<Utc>) -> Option<&Account> {
    let (mut best, mut best_score) = (None, f64::NEG_INFINITY);
    for account in accounts {
        if !matches!(status(account, now), Status::Available | Status::Low) {
            continue;
        }
        let weighted = account.windows.len() == 2
            && account.windows.iter().any(|w| w.id == "weekly")
            && account.windows.iter().any(|w| w.id == "five-hour");
        let score = account
            .windows
            .iter()
            .map(|window| {
                let weight = if weighted {
                    if window.id == "weekly" { 0.7 } else { 0.3 }
                } else {
                    1.0 / account.windows.len() as f64
                };
                (100.0 - rounded(window.used_percent)) * weight
            })
            .sum::<f64>();
        if score > best_score {
            best = Some(account);
            best_score = score;
        }
    }
    best
}

pub fn countdown(reset: Option<&str>, now: DateTime<Utc>) -> String {
    let Some(reset) = reset.and_then(reset_time) else {
        return "Unknown reset".into();
    };
    let ms = (reset - now).num_milliseconds();
    if ms <= 0 {
        return "Reset reached".into();
    }
    let mins = (ms + 59_999) / 60_000;
    match (mins / 1440, (mins % 1440) / 60, mins % 60) {
        (d, h, m) if d > 0 => format!("{d}d {h}h {m}m"),
        (_, h, m) if h > 0 => format!("{h}h {m}m"),
        (_, _, m) => format!("{m}m"),
    }
}

/// After this delay the minute-rounded text or reset state can first change.
/// Expired and unknown resets do not schedule any further redraws.
pub fn next_countdown_update(
    accounts: &[Account],
    now: DateTime<Utc>,
) -> Option<std::time::Duration> {
    accounts
        .iter()
        .flat_map(|account| &account.windows)
        .filter_map(|window| reset_time(window.reset_at.as_deref()?))
        .filter_map(|reset| {
            let micros = (reset - now).num_microseconds()?;
            if micros <= 0 {
                return None;
            }
            let until_boundary = ((micros - 1) % 60_000_000 + 1) as u64;
            // Do not repeatedly wake early due to timer granularity.
            Some(std::time::Duration::from_micros(until_boundary + 2_000))
        })
        .min()
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn valid_string(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 240 && !s.chars().any(char::is_control)
}

impl State {
    pub fn validate(&self) -> io::Result<()> {
        if self.version != 1 || self.accounts.len() > MAX_ACCOUNTS {
            return Err(invalid("Unsupported version or too many accounts"));
        }
        let mut ids = HashSet::new();
        for a in &self.accounts {
            if !valid_string(&a.id)
                || !valid_string(&a.label)
                || !valid_string(&a.plan)
                || !ids.insert(&a.id)
                || reset_time(&a.updated_at).is_none()
                || a.windows.len() > MAX_WINDOWS
            {
                return Err(invalid("Invalid or duplicate account"));
            }
            let mut ids = HashSet::new();
            for w in &a.windows {
                if !valid_string(&w.id)
                    || !valid_string(&w.label)
                    || !ids.insert(&w.id)
                    || !(0.0..=100.0).contains(&w.used_percent)
                    || w.reset_at
                        .as_deref()
                        .is_some_and(|s| reset_time(s).is_none())
                {
                    return Err(invalid("Invalid or duplicate quota window"));
                }
            }
        }
        Ok(())
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let data = match bounded_read(path) {
            Ok(data) => data,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let state: Self =
            serde_json::from_slice(&data).map_err(|_| invalid("State is not valid JSON"))?;
        state.validate()?;
        Ok(state)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        self.validate()?;
        let data = serde_json::to_vec(self).map_err(io::Error::other)?;
        if data.len() > MAX_BYTES {
            return Err(invalid("State is too large"));
        }
        let parent = path
            .parent()
            .ok_or_else(|| invalid("Missing state directory"))?;
        fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(&data)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }

    // Only the user-selected account JSON is read. Browser profiles and sync credentials
    // are not opened or reused; collector rows cannot turn into apparently fresh manual rows.
    pub fn import_manual(&mut self, data: &[u8]) -> io::Result<(usize, usize)> {
        if data.len() > MAX_BYTES {
            return Err(invalid("Input is too large"));
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "lowercase")]
        enum Source {
            Manual,
            Collector,
        }
        #[derive(Deserialize)]
        struct Legacy {
            #[serde(flatten)]
            account: Account,
            source: Option<Source>,
        }
        let incoming: Vec<Legacy> =
            serde_json::from_slice(data).map_err(|_| invalid("Expected legacy accounts JSON"))?;
        if incoming.len() > MAX_ACCOUNTS {
            return Err(invalid("Too many accounts"));
        }
        let mut candidate = self.clone();
        let mut added = 0;
        let mut skipped = 0;
        for row in incoming {
            if matches!(row.source, Some(Source::Collector))
                || candidate.accounts.iter().any(|a| a.id == row.account.id)
            {
                skipped += 1;
            } else {
                candidate.accounts.push(row.account);
                added += 1;
            }
        }
        candidate.validate()?;
        *self = candidate;
        Ok((added, skipped))
    }
}

pub fn bounded_read(path: &Path) -> io::Result<Vec<u8>> {
    if !fs::metadata(path)?.is_file() {
        return Err(invalid("Expected a regular file"));
    }
    let mut data = Vec::new();
    File::open(path)?
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut data)?;
    if data.len() > MAX_BYTES {
        return Err(invalid("File is too large"));
    }
    Ok(data)
}

pub mod tokens;

pub mod advisor;

pub mod codex_quota;

pub mod codex_consent;

pub mod codex_wire;

pub mod codex_login;

#[cfg(any(test, windows))]
pub mod windows_callback;
