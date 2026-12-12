//! Test only: spawns this exact test executable, never Codex or a shell.
use quotaops_native::codex_consent::ConnectionStamp;
use quotaops_native::codex_wire::{Frame, ProbeError, TrustedExchange, read_once};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const CAP: usize = 64 * 1024;
const NOW: i64 = 1_800_000_000;
const STAMP: ConnectionStamp = ConnectionStamp {
    connection: 1,
    generation: 1,
};
const POLL: Duration = Duration::from_millis(5);
const TIME: Duration = Duration::from_secs(5);

enum Work {
    Send(Vec<u8>),
}

struct Pipe {
    child: Child,
    input: Option<SyncSender<Work>>,
    acks: Receiver<io::Result<()>>,
    lines: Receiver<Result<Vec<u8>, ProbeError>>,
    stop: Receiver<()>,
    workers: Vec<JoinHandle<()>>,
    reaped: bool,
    _cwd: tempfile::TempDir,
}

impl Pipe {
    fn new(mode: &'static str) -> (Self, mpsc::Sender<()>) {
        let cwd = tempfile::tempdir().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--fake-quota-provider", mode])
            .env_clear()
            .current_dir(cwd.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (input, writes) = mpsc::sync_channel(0);
        let (acked, acks) = mpsc::sync_channel(1);
        let (frames, lines) = mpsc::sync_channel(1);
        let (cancel, stop) = mpsc::channel();
        let writer = thread::spawn(move || {
            while let Ok(Work::Send(line)) = writes.recv() {
                if acked
                    .try_send(stdin.write_all(&line).and_then(|_| stdin.flush()))
                    .is_err()
                {
                    break;
                }
            }
        });
        let reader = thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                // read_until on a limited view caps buffer growth even without LF.
                let mut line = Vec::new();
                let result = match (&mut reader)
                    .take((CAP + 1) as u64)
                    .read_until(b'\n', &mut line)
                {
                    Ok(0) => break,
                    Ok(_) if line.last() == Some(&b'\n') => {
                        line.pop();
                        Ok(line)
                    }
                    Ok(_) => Err(ProbeError::InvalidReply),
                    Err(_) => Err(ProbeError::Transport),
                };
                let invalid = result.is_err();
                if frames.try_send(result).is_err() || invalid {
                    break;
                }
            }
        });
        (
            Self {
                child,
                input: Some(input),
                acks,
                lines,
                stop,
                workers: vec![writer, reader],
                reaped: false,
                _cwd: cwd,
            },
            cancel,
        )
    }

    fn send(&mut self, line: &[u8], deadline: Instant) -> Result<(), ProbeError> {
        if line.len() > CAP || !line.ends_with(b"\n") || line[..line.len() - 1].contains(&b'\n') {
            return Err(ProbeError::InvalidReply);
        }
        let mut work = Work::Send(line.to_vec());
        loop {
            self.check(deadline)?;
            match self
                .input
                .as_ref()
                .ok_or(ProbeError::Transport)?
                .try_send(work)
            {
                Ok(()) => break,
                Err(mpsc::TrySendError::Full(returned)) => {
                    work = returned;
                    thread::sleep(POLL);
                }
                Err(mpsc::TrySendError::Disconnected(_)) => return Err(ProbeError::Transport),
            }
        }
        self.receive(&self.acks, deadline)?
            .map_err(|_| ProbeError::Transport)
    }

    fn check(&self, deadline: Instant) -> Result<(), ProbeError> {
        if self.stop.try_recv().is_ok() {
            return Err(ProbeError::Transport);
        }
        if Instant::now() >= deadline {
            return Err(ProbeError::Timeout);
        }
        Ok(())
    }

    fn receive<T>(&self, rx: &Receiver<T>, deadline: Instant) -> Result<T, ProbeError> {
        loop {
            self.check(deadline)?;
            match rx.try_recv() {
                Ok(value) => return Ok(value),
                Err(TryRecvError::Disconnected) => return Err(ProbeError::Transport),
                Err(TryRecvError::Empty) => thread::sleep(POLL),
            }
        }
    }

    fn finish(&mut self, force: bool) -> ExitStatus {
        self.input.take();
        if force {
            // This child never creates descendants. No inference about tree cleanup.
            let _ = self.child.kill();
        } else {
            let deadline = Instant::now() + TIME;
            while self.child.try_wait().unwrap().is_none() {
                if Instant::now() >= deadline {
                    let _ = self.child.kill();
                    break;
                }
                thread::sleep(POLL);
            }
        }
        let status = self.child.wait().unwrap();
        self.reaped = true;
        for worker in self.workers.drain(..) {
            worker.join().unwrap();
        }
        status
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        if !self.reaped {
            self.input.take();
            let _ = self.child.kill();
            let _ = self.child.wait();
            for worker in self.workers.drain(..) {
                let _ = worker.join();
            }
        }
    }
}

impl TrustedExchange for Pipe {
    fn request(&mut self, line: &[u8], deadline: Instant) -> Result<Frame, ProbeError> {
        self.send(line, deadline)?;
        let body = self.receive(&self.lines, deadline)??;
        Ok(Frame {
            body,
            stamp: STAMP,
            received: Instant::now(),
            received_unix: NOW,
        })
    }

    fn notify(&mut self, line: &[u8], deadline: Instant) -> Result<(), ProbeError> {
        self.send(line, deadline)
    }

    fn stamp(&self) -> ConnectionStamp {
        STAMP
    }
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn unix_now(&self) -> i64 {
        NOW
    }
}

fn fake(mode: &str) {
    // No browser, filesystem state, credentials, command execution or network.
    let mut out = io::stdout().lock();
    let mut previous = 0;
    let mut initialized = false;
    for line in io::stdin().lock().lines() {
        let req: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let method = req["method"].as_str().unwrap();
        if method == "initialized" {
            assert_eq!(previous, 1);
            assert!(!initialized);
            initialized = true;
            continue;
        }
        let id = req["id"].as_u64().unwrap();
        assert_eq!(id, previous + 1);
        previous = id;
        assert_eq!(initialized, id > 1);
        assert_eq!(
            method,
            [
                "initialize",
                "config/read",
                "account/read",
                "accountSession/list",
                "accountSession/list",
                "account/rateLimits/read",
                "accountSession/list"
            ][(id - 1) as usize]
        );
        match mode {
            "oversize" => {
                let _ = out.write_all(&vec![b'x'; CAP + 1]);
                return;
            }
            "truncated" => {
                out.write_all(b"{}").unwrap();
                return;
            }
            "closed" => return,
            "stall" => thread::sleep(Duration::from_secs(60)),
            "declined" => assert_ne!(method, "account/rateLimits/read"),
            "ok" => (),
            _ => panic!("unknown fixture"),
        }
        let result = match method {
            "initialize" => json!({"userAgent":"synthetic-pipe"}),
            "config/read" => {
                json!({"config":{"model_provider":"openai","chatgpt_base_url":"https://chatgpt.com/backend-api"}})
            }
            "account/read" => {
                json!({"account":{"type":"chatgpt"},"userId":"synthetic","workspaceRouting":{"chatgptAccountId":"workspace","backendOrigin":"https://chatgpt.com","accountRoutingOverride":"NO_CONSTRAINT"}})
            }
            "accountSession/list" => {
                json!({"activeSessionId":"login","sessions":[{"sessionId":"login","userId":"synthetic","isActive":true,"selectedWorkspaceAccountId":"workspace","workspaces":[{"accountId":"workspace","canAccessWithSession":true}]}]})
            }
            "account/rateLimits/read" => {
                json!({"accountId":"workspace","rateLimits":{"limitId":"codex","primary":{"usedPercent":90,"windowDurationMins":10080,"resetsAt":NOW+9000},"secondary":{"usedPercent":25,"windowDurationMins":300,"resetsAt":NOW+2000}}})
            }
            _ => panic!("unexpected method"),
        };
        writeln!(out, "{}", json!({"id": id, "result": result})).unwrap();
        out.flush().unwrap();
    }
    assert_eq!(previous, if mode == "ok" { 7 } else { 4 });
}

fn main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--fake-quota-provider") {
        fake(&args.next().unwrap());
        return;
    }
    let (mut child, _cancel) = Pipe::new("ok");
    let quota = read_once(&mut child, |user, workspace| {
        (user, workspace) == ("synthetic", "workspace")
    })
    .unwrap();
    assert_eq!(
        (quota.five_hour.used_percent, quota.weekly.used_percent),
        (25, 90)
    );
    assert!(child.finish(false).success());
    let (mut child, _cancel) = Pipe::new("declined");
    assert_eq!(
        read_once(&mut child, |_, _| false),
        Err(ProbeError::Declined)
    );
    assert!(child.finish(false).success());
    for (mode, expected) in [
        ("oversize", ProbeError::InvalidReply),
        ("truncated", ProbeError::InvalidReply),
        ("closed", ProbeError::Transport),
    ] {
        let (mut child, _cancel) = Pipe::new(mode);
        assert_eq!(
            read_once(&mut child, |_, _| panic!("no approval expected")),
            Err(expected)
        );
        assert!(child.finish(false).success());
    }
    let (mut child, _cancel) = Pipe::new("stall");
    let init = b"{\"id\":1,\"method\":\"initialize\"}\n";
    assert!(matches!(
        child.request(b"{}\n{}\n", Instant::now() + TIME),
        Err(ProbeError::InvalidReply)
    ));
    child.send(init, Instant::now() + TIME).unwrap();
    assert!(matches!(
        child.receive(&child.lines, Instant::now() + Duration::from_millis(100)),
        Err(ProbeError::Timeout)
    ));
    assert!(!child.finish(true).success());
    let (mut child, cancel) = Pipe::new("stall");
    // Stage a real write first, then cancel while awaiting the stalled response.
    let deadline = Instant::now() + TIME;
    child
        .send(b"{\"id\":1,\"method\":\"initialize\"}\n", deadline)
        .unwrap();
    let signal = thread::spawn(move || {
        thread::sleep(Duration::from_millis(30));
        cancel.send(()).unwrap();
    });
    assert!(matches!(
        child.receive(&child.lines, deadline),
        Err(ProbeError::Transport)
    ));
    signal.join().unwrap();
    assert!(!child.finish(true).success());
    println!(
        "Synthetic Codex pipe fixture: success, refusal, oversize/truncation/EOF, timeout and cancellation; child reaped in each case"
    );
}
