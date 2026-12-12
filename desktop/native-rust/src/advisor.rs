use crate::{Account, Provider, reset_time};
use chrono::{DateTime, TimeDelta, Utc};
use std::collections::HashSet;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Task {
    Quick,
    #[default]
    Coding,
    Heavy,
}

impl Task {
    pub fn label(self) -> &'static str {
        match self {
            Self::Quick => "Quick fix",
            Self::Coding => "Coding session",
            Self::Heavy => "Heavy development",
        }
    }

    pub fn reserve(self) -> f64 {
        match self {
            Self::Quick => 5.0,
            Self::Coding => 15.0,
            Self::Heavy => 25.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exclusion {
    Stale,
    Invalid,
    ResetDue,
    Exhausted,
    UnknownReset,
}

impl Exclusion {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stale => "No recent confirmed quota reading.",
            Self::Invalid => "Missing or invalid quota data.",
            Self::ResetDue => "A reset is due or invalid. Verify current usage.",
            Self::Exhausted => "At least one quota is exhausted.",
            Self::UnknownReset => "Reset time unknown. Verify current usage.",
        }
    }
}

#[derive(Debug)]
pub struct Candidate<'a> {
    pub account: &'a Account,
    pub score: f64,
    pub headroom: f64,
    pub fit: bool,
}

#[derive(Debug, Default)]
pub struct Advice<'a> {
    pub candidates: Vec<Candidate<'a>>,
    pub excluded: Vec<(&'a Account, Exclusion)>,
    pub upcoming_reset: Option<(&'a Account, DateTime<Utc>)>,
    pub recommended: Option<&'a Account>,
}

pub fn advise(
    accounts: &[Account],
    provider: Provider,
    task: Task,
    now: DateTime<Utc>,
) -> Advice<'_> {
    let mut out = Advice::default();
    for a in accounts.iter().filter(|a| a.provider == provider) {
        if reset_time(&a.updated_at).is_none_or(|at| at > now || now - at > TimeDelta::hours(24)) {
            out.excluded.push((a, Exclusion::Stale));
            continue;
        }
        let mut ids = HashSet::new();
        if a.windows.is_empty()
            || a.windows
                .iter()
                .any(|w| !ids.insert(&w.id) || !(0.0..=100.0).contains(&w.used_percent))
        {
            out.excluded.push((a, Exclusion::Invalid));
            continue;
        }
        if a.windows.iter().any(|w| {
            w.reset_at
                .as_deref()
                .is_some_and(|s| reset_time(s).is_none_or(|t| t <= now))
        }) {
            out.excluded.push((a, Exclusion::ResetDue));
            continue;
        }
        let mut limiting = a
            .windows
            .iter()
            .filter(|w| 100.0 - w.used_percent < task.reserve())
            .peekable();
        if limiting.peek().is_some() {
            let at = limiting.try_fold(now, |latest, w| {
                w.reset_at
                    .as_deref()
                    .and_then(reset_time)
                    .map(|t| latest.max(t))
            });
            if let Some(at) = at
                && at - now <= TimeDelta::hours(1)
                && out
                    .upcoming_reset
                    .is_none_or(|(other, t)| (at, &a.id) < (t, &other.id))
            {
                out.upcoming_reset = Some((a, at));
            }
        }
        if a.windows.iter().any(|w| w.used_percent >= 100.0) {
            out.excluded.push((a, Exclusion::Exhausted));
            continue;
        }
        if a.windows.iter().any(|w| w.reset_at.is_none()) {
            out.excluded.push((a, Exclusion::UnknownReset));
            continue;
        }
        let headrooms = a.windows.iter().map(|w| 100.0 - w.used_percent);
        let headroom = headrooms.clone().fold(100.0, f64::min);
        let average = headrooms.sum::<f64>() / a.windows.len() as f64;
        // A manual reading never generates a trend. This is the manual
        // weighting from the current Advisor with projected = remaining.
        let score = 0.65 * headroom + 0.25 * headroom + 0.10 * average;
        out.candidates.push(Candidate {
            account: a,
            score,
            headroom,
            fit: headroom >= task.reserve(),
        });
    }
    out.candidates.sort_by(|a, b| {
        b.fit
            .cmp(&a.fit)
            .then_with(|| b.score.total_cmp(&a.score))
            .then_with(|| a.account.id.cmp(&b.account.id))
    });
    out.recommended = out.candidates.iter().find(|c| c.fit).map(|c| c.account);
    out
}
