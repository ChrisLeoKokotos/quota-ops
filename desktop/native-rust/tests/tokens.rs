use chrono::{DateTime, Local};
use quotaops_native::tokens::{Source, Totals, scan};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

const WHEN: &str = "2026-12-11T12:15:00Z";

fn logs(home: &Path, file: &str, records: &[Value]) {
    let path = home.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut jsonl = String::new();
    for row in records {
        jsonl.push_str(&row.to_string());
        jsonl.push('\n');
    }
    fs::write(path, jsonl).unwrap();
}

fn claude_record(id: &str, usage: Value) -> Value {
    json!({"type":"assistant","timestamp":WHEN,"message":{"id":id,"model":"test","usage":usage,
        "content":[{"type":"text","text":"synthetic private content not surfaced"}]}})
}

fn codex_count(when: &str, input: u64, output: u64, cache: u64) -> Value {
    json!({"type":"event_msg","timestamp":when,"payload":{"type":"token_count","info":{"total_token_usage":{
        "input_tokens":input,"output_tokens":output,"cached_input_tokens":cache}}}})
}

#[test]
fn claude_dedup_takes_component_max_and_sums_iterations() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    logs(
        path,
        ".claude/projects/demo/main.jsonl",
        &[
            claude_record(
                "msg-one",
                json!({"input_tokens":4,"cache_read_input_tokens":8,"output_tokens":2}),
            ),
            claude_record(
                "msg-two",
                json!({"input_tokens":999,"iterations":[{"input_tokens":8,"cache_read_input_tokens":3},{"output_tokens":5,"cache_creation_input_tokens":2}]}),
            ),
        ],
    );
    logs(
        path,
        ".claude/projects/demo/copy.jsonl",
        &[claude_record(
            "msg-one",
            json!({"input_tokens":4,"output_tokens":7}),
        )],
    );
    logs(
        path,
        ".codex/sessions/out-of-scope.jsonl",
        &[claude_record("out-of-scope", json!({"input_tokens":999}))],
    );
    let snapshot = scan(path, Source::Claude, &AtomicBool::new(false)).unwrap();
    assert!(snapshot.available && !snapshot.partial);
    assert_eq!(snapshot.files_read, 2);
    assert_eq!(
        snapshot.all_time,
        Totals {
            input: 12,
            output: 12,
            cache_read: 11,
            cache_write: 2,
            total: 37
        }
    );
    let day = DateTime::parse_from_rfc3339(WHEN)
        .unwrap()
        .with_timezone(&Local)
        .date_naive();
    assert_eq!(snapshot.trailing_days(day, 1), snapshot.all_time);
    assert_eq!(
        snapshot.trailing_days(day.pred_opt().unwrap(), 1),
        Totals::default()
    );
}

#[test]
fn codex_child_replay_and_archived_duplicate_do_not_add_usage() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let root = [
        json!({"type":"session_meta","timestamp":WHEN,"payload":{"id":"root"}}),
        codex_count(WHEN, 100, 20, 60),
        codex_count(WHEN, 100, 20, 60),
    ];
    logs(path, ".codex/sessions/root.jsonl", &root);
    logs(path, ".codex/archived_sessions/root-copy.jsonl", &root);
    let at = DateTime::parse_from_rfc3339(WHEN).unwrap().timestamp();
    let child = [
        json!({"type":"session_meta","timestamp":WHEN,"payload":{"id":"child","forked_from_id":"root"}}),
        codex_count(WHEN, 100, 20, 60),
        json!({"type":"event_msg","timestamp":WHEN,"payload":{"type":"task_started","started_at":at}}),
        codex_count("2026-12-11T12:15:01Z", 130, 25, 70),
    ];
    logs(path, ".codex/sessions/child.jsonl", &child);
    let snapshot = scan(path, Source::Codex, &AtomicBool::new(false)).unwrap();
    assert!(snapshot.available && !snapshot.partial);
    assert_eq!(snapshot.files_read, 3);
    assert_eq!(
        snapshot.all_time,
        Totals {
            input: 130,
            output: 25,
            cache_read: 70,
            cache_write: 0,
            total: 155
        }
    );
}

#[test]
fn oversized_and_malformed_lines_are_partial_without_losing_valid_lines() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    logs(path, ".claude/projects/case.jsonl", &[]);
    let mut body = vec![b'x'; 2 * 1024 * 1024 + 64];
    body.extend_from_slice(b"\n{bad json}\n");
    body.extend_from_slice(
        claude_record("valid", json!({"input_tokens":4}))
            .to_string()
            .as_bytes(),
    );
    body.extend_from_slice(b"\n");
    fs::write(path.join(".claude/projects/case.jsonl"), body).unwrap();
    let snapshot = scan(path, Source::Claude, &AtomicBool::new(false)).unwrap();
    assert!(snapshot.partial);
    assert_eq!(snapshot.all_time.total, 4);
}

#[test]
fn empty_source_and_canceled_scan_do_not_masquerade_as_observed_zero() {
    let home = tempfile::tempdir().unwrap();
    assert!(
        !scan(home.path(), Source::Claude, &AtomicBool::new(false))
            .unwrap()
            .available
    );
    assert!(scan(home.path(), Source::Claude, &AtomicBool::new(true)).is_none());
}

#[cfg(unix)]
#[test]
fn scanner_skips_an_external_symlink() {
    let home = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    logs(
        other.path(),
        "should-not-read.jsonl",
        &[claude_record("hidden", json!({"input_tokens":99}))],
    );
    fs::create_dir_all(home.path().join(".claude/projects")).unwrap();
    std::os::unix::fs::symlink(other.path(), home.path().join(".claude/projects/link")).unwrap();
    let snapshot = scan(home.path(), Source::Claude, &AtomicBool::new(false)).unwrap();
    assert!(snapshot.partial);
    assert_eq!(snapshot.files_read, 0);
    assert_eq!(snapshot.all_time.total, 0);
}
