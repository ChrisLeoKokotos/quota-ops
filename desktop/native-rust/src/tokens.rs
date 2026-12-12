use chrono::{DateTime, Days, Local, NaiveDate};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File, Metadata},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime},
};

const MAX_LINE: usize = 2 * 1024 * 1024;
const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_SCAN: u64 = 256 * 1024 * 1024;
const MAX_FILES: usize = 10_000;
const MAX_ENTRIES: usize = 100_000;
const MAX_RECORDS: usize = 100_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Claude,
    Codex,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "OpenAI Codex",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub total: u64,
}

impl Totals {
    fn add(&mut self, o: Self) {
        self.input = self.input.saturating_add(o.input);
        self.output = self.output.saturating_add(o.output);
        self.cache_read = self.cache_read.saturating_add(o.cache_read);
        self.cache_write = self.cache_write.saturating_add(o.cache_write);
        self.total = self.total.saturating_add(o.total);
    }

    fn max_claude(self, o: Self) -> Self {
        Self {
            input: self.input.max(o.input),
            output: self.output.max(o.output),
            cache_read: self.cache_read.max(o.cache_read),
            cache_write: self.cache_write.max(o.cache_write),
            total: 0,
        }
        .for_claude()
    }

    fn for_claude(mut self) -> Self {
        self.total = self
            .input
            .saturating_add(self.output)
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write);
        self
    }

    fn for_codex(mut self) -> Self {
        // Cached tokens are already part of Codex input.
        self.cache_read = self.cache_read.min(self.input);
        self.cache_write = self.cache_write.min(self.input - self.cache_read);
        self.total = self.input.saturating_add(self.output);
        self
    }

    fn delta(self, previous: Self) -> Self {
        Self {
            input: self.input.saturating_sub(previous.input),
            output: self.output.saturating_sub(previous.output),
            cache_read: self.cache_read.saturating_sub(previous.cache_read),
            cache_write: self.cache_write.saturating_sub(previous.cache_write),
            total: 0,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub all_time: Totals,
    pub files_read: usize,
    pub partial: bool,
    pub available: bool,
    days: BTreeMap<NaiveDate, Totals>,
}

impl Snapshot {
    pub fn trailing_days(&self, today: NaiveDate, count: u64) -> Totals {
        let Some(lower) = today.checked_sub_days(Days::new(count.saturating_sub(1))) else {
            return Totals::default();
        };
        let mut totals = Totals::default();
        for row in self.days.range(lower..=today).map(|(_, row)| row) {
            totals.add(*row);
        }
        totals
    }

    fn record(&mut self, date: Option<NaiveDate>, totals: Totals) {
        self.all_time.add(totals);
        if let Some(date) = date {
            self.days.entry(date).or_default().add(totals);
        }
    }
}

fn num(v: &Value) -> u64 {
    v.as_f64()
        .filter(|n| (0.0..=9_007_199_254_740_991.0).contains(n))
        .map_or(0, |n| n as u64)
}

fn aliases(v: &Value, names: &[&str]) -> u64 {
    names
        .iter()
        .find_map(|k| v.get(k).filter(|x| !x.is_null()))
        .map_or(0, num)
}

fn timestamp(value: &Value) -> Option<DateTime<chrono::FixedOffset>> {
    DateTime::parse_from_rfc3339(value.as_str()?).ok()
}

fn day(record: &Value) -> Option<NaiveDate> {
    Some(
        timestamp(&record["timestamp"])?
            .with_timezone(&Local)
            .date_naive(),
    )
}

fn nonempty(v: &Value) -> Option<&str> {
    v.as_str().filter(|value| !value.trim().is_empty())
}

struct Record {
    id: String,
    date: Option<NaiveDate>,
    totals: Totals,
}

fn claude_usage(v: &Value) -> Totals {
    Totals {
        input: num(&v["input_tokens"]),
        output: num(&v["output_tokens"]),
        cache_read: num(&v["cache_read_input_tokens"]),
        cache_write: num(&v["cache_creation_input_tokens"]),
        total: 0,
    }
    .for_claude()
}

fn claude(record: &Value) -> Option<Record> {
    if record["type"] != "assistant" || record["message"]["model"] == "<synthetic>" {
        return None;
    }
    let message = &record["message"];
    let usage = &message["usage"];
    let totals = match usage["iterations"].as_array().filter(|v| !v.is_empty()) {
        Some(iterations) => {
            let mut sum = Totals::default();
            for entry in iterations {
                sum.add(claude_usage(entry));
            }
            sum
        }
        None => claude_usage(usage),
    };
    if totals.total == 0 {
        return None;
    }
    let id = nonempty(&message["id"])
        .or_else(|| nonempty(&record["uuid"]))
        .map(str::to_owned)
        .or_else(|| {
            Some(format!(
                "{}:{}",
                record["sessionId"].as_str().unwrap_or_default(),
                nonempty(&record["requestId"])?
            ))
        })?;
    Some(Record {
        id,
        date: day(record),
        totals,
    })
}

fn codex_usage(v: &Value) -> Option<Totals> {
    if !v.is_object() {
        return None;
    }
    Some(Totals {
        input: aliases(v, &["input_tokens", "prompt_tokens", "input"]),
        output: aliases(v, &["output_tokens", "completion_tokens", "output"]),
        cache_read: aliases(
            v,
            &[
                "cached_input_tokens",
                "cache_read_input_tokens",
                "cached_tokens",
            ],
        ),
        cache_write: aliases(
            v,
            &["cache_write_input_tokens", "cache_creation_input_tokens"],
        ),
        total: 0,
    })
}

#[derive(Default)]
struct CodexState {
    session: Option<String>,
    replay: Option<Option<f64>>,
    cumulative: Option<Totals>,
}

fn codex(record: &Value, state: &mut CodexState) -> Option<Record> {
    let details = &record["payload"];
    if record["type"] == "session_meta" && details.is_object() && state.session.is_none() {
        let id = nonempty(&details["id"]).or_else(|| nonempty(&details["session_id"]));
        state.session = Some(
            id.filter(|id| id.len() <= 256)
                .unwrap_or_default()
                .to_owned(),
        );
        let child = nonempty(&details["forked_from_id"]).is_some()
            || nonempty(&details["parent_thread_id"]).is_some()
            || details["thread_source"] == "subagent"
            || !matches!(
                &details["source"]["subagent"],
                Value::Null | Value::Bool(false)
            );
        if child {
            state.replay =
                Some(timestamp(&record["timestamp"]).map(|t| t.timestamp_millis() as f64 / 1000.0));
        }
    }
    if record["type"] != "event_msg" {
        return None;
    }
    if details["type"] == "task_started" {
        if let Some(known_at) = state.replay {
            let threshold =
                known_at.or_else(|| timestamp(&record["timestamp"]).map(|t| t.timestamp() as f64));
            if let Some((started, bound)) = details["started_at"].as_f64().zip(threshold)
                && started >= bound
            {
                state.replay = None;
            }
        }
        return None;
    }
    if details["type"] != "token_count" {
        return None;
    }
    let info = &details["info"];
    let cumulative = codex_usage(&info["total_token_usage"]);
    if state.replay.is_some() {
        if cumulative.is_some() {
            state.cumulative = cumulative;
        }
        return None;
    }
    if cumulative.is_some() && cumulative == state.cumulative {
        return None;
    }
    let usage = codex_usage(&info["last_token_usage"])
        .or_else(|| cumulative.map(|c| c.delta(state.cumulative.unwrap_or_default())));
    if cumulative.is_some() {
        state.cumulative = cumulative;
    }
    let usage = usage?;
    if usage == Totals::default() {
        return None;
    }
    let id = format!(
        "{}:{}:{}:{}:{}:{}",
        state.session.as_deref().unwrap_or_default(),
        record["timestamp"].as_str().unwrap_or_default(),
        usage.input,
        usage.output,
        usage.cache_read,
        usage.cache_write
    );
    Some(Record {
        id,
        date: day(record),
        totals: usage.for_codex(),
    })
}

fn safe_metadata(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.file_type().is_symlink()
}

// Fail closed on links, junctions and unexpected paths. The selected source's
// standard directory is the only one walked, and only JSONL files are opened.
fn safe_dir(home: &Path, relative: &Path) -> bool {
    let mut path = home.to_path_buf();
    for component in relative.components() {
        path.push(component);
        if !fs::symlink_metadata(&path).is_ok_and(|m| safe_metadata(&m) && m.is_dir()) {
            return false;
        }
    }
    true
}

pub fn scan(home: &Path, source: Source, cancel: &AtomicBool) -> Option<Snapshot> {
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let deadline = Instant::now() + Duration::from_secs(12);
    let expired = || cancel.load(Ordering::Relaxed) || Instant::now() >= deadline;
    let roots: &[&str] = match source {
        Source::Claude => &[".claude/projects"],
        Source::Codex => &[".codex/sessions", ".codex/archived_sessions"],
    };
    let mut pending = Vec::new();
    let mut result = Snapshot::default();
    for relative in roots.iter().map(Path::new) {
        if safe_dir(home, relative) {
            pending.push(home.join(relative));
        } else {
            // A missing archive is normal; inaccessible or unsafe roots are not.
            result.partial |= fs::symlink_metadata(home.join(relative))
                .err()
                .is_none_or(|error| error.kind() != std::io::ErrorKind::NotFound);
        }
    }
    result.available = !pending.is_empty();
    let mut files = Vec::<(SystemTime, PathBuf)>::new();
    let mut entries = 0;
    'walk: while let Some(dir) = pending.pop() {
        if expired() {
            result.partial = true;
            break;
        }
        if !dir
            .strip_prefix(home)
            .is_ok_and(|rest| safe_dir(home, rest))
        {
            result.partial = true;
            continue;
        }
        let Ok(read_dir) = fs::read_dir(dir) else {
            result.partial = true;
            continue;
        };
        for entry in read_dir {
            if files.len() >= MAX_FILES || entries >= MAX_ENTRIES || expired() {
                result.partial = true;
                break 'walk;
            }
            entries += 1;
            let Ok(entry) = entry else {
                result.partial = true;
                continue;
            };
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                result.partial = true;
                continue;
            };
            if !safe_metadata(&meta) {
                result.partial = true;
                continue;
            }
            if meta.is_dir() {
                pending.push(path);
            } else if meta.is_file() && path.extension().is_some_and(|ext| ext == "jsonl") {
                files.push((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), path));
            }
        }
    }
    files.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut claude_seen: HashMap<String, (Option<NaiveDate>, Totals)> = HashMap::new();
    let mut codex_seen = HashSet::new();
    let mut remaining = MAX_SCAN;
    'files: for (_, path) in files {
        if expired() || remaining == 0 {
            result.partial = true;
            break;
        }
        if !path
            .parent()
            .and_then(|p| p.strip_prefix(home).ok())
            .is_some_and(|relative| safe_dir(home, relative))
        {
            result.partial = true;
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            result.partial = true;
            continue;
        };
        if !safe_metadata(&meta) || !meta.is_file() || meta.len() >= MAX_FILE {
            result.partial = true;
            continue;
        }
        let Ok(file) = File::open(path) else {
            result.partial = true;
            continue;
        };
        let limit = remaining.min(MAX_FILE);
        let mut reader = BufReader::new(file.take(limit));
        let mut buffer = Vec::new();
        let mut oversize = false;
        let mut state = CodexState::default();
        let mut consumed = 0u64;
        loop {
            if expired() {
                result.partial = true;
                break 'files;
            }
            let Ok(bytes) = reader.fill_buf() else {
                result.partial = true;
                break;
            };
            if bytes.is_empty() {
                if consumed == limit || oversize || !buffer.is_empty() {
                    result.partial = true;
                }
                result.files_read += 1;
                break;
            }
            let newline = bytes.iter().position(|&b| b == b'\n');
            let count = newline.map_or(bytes.len(), |index| index + 1);
            if !oversize && buffer.len() + count <= MAX_LINE {
                buffer.extend_from_slice(&bytes[..count]);
            } else {
                oversize = true;
            }
            reader.consume(count);
            consumed += count as u64;
            remaining -= count as u64;
            if newline.is_none() {
                continue;
            }
            if oversize {
                result.partial = true;
            } else if let Ok(value) = serde_json::from_slice::<Value>(&buffer) {
                let found = match source {
                    Source::Claude => claude(&value),
                    Source::Codex => codex(&value, &mut state),
                };
                if let Some(record) = found {
                    if record.id.len() > 512
                        || record.id.is_empty()
                        || (source == Source::Codex
                            && state.session.as_deref().is_none_or(str::is_empty))
                    {
                        result.partial = true;
                    } else if source == Source::Claude {
                        if let Some(old) = claude_seen.get_mut(&record.id) {
                            old.0 = old.0.or(record.date);
                            old.1 = old.1.max_claude(record.totals);
                        } else {
                            if claude_seen.len() == MAX_RECORDS {
                                result.partial = true;
                                break 'files;
                            }
                            claude_seen.insert(record.id, (record.date, record.totals));
                        }
                    } else {
                        if codex_seen.len() == MAX_RECORDS {
                            result.partial = true;
                            break 'files;
                        }
                        if codex_seen.insert(record.id) {
                            result.record(record.date, record.totals);
                        }
                    }
                }
            } else if buffer.iter().any(|b| !b.is_ascii_whitespace()) {
                result.partial = true;
            }
            buffer.clear();
            oversize = false;
        }
    }
    for (date, totals) in claude_seen.into_values() {
        result.record(date, totals);
    }
    if cancel.load(Ordering::Relaxed) {
        None
    } else {
        Some(result)
    }
}
