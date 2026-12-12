use chrono::Local;
use eframe::egui;
use quotaops_native::tokens::{Snapshot, Source, scan};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

struct ScanJob {
    source: Source,
    cancel: Arc<AtomicBool>,
    result: mpsc::Receiver<Option<Snapshot>>,
    worker: thread::JoinHandle<()>,
}

impl ScanJob {
    fn request_cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct TokenPanel {
    displayed: [Option<Snapshot>; 2],
    job: Option<ScanJob>,
    days: u64,
    error: Option<&'static str>,
}

impl TokenPanel {
    fn index(source: Source) -> usize {
        match source {
            Source::Claude => 0,
            Source::Codex => 1,
        }
    }

    pub fn clear(&mut self) {
        self.displayed = [None, None];
        self.error = None;
        if let Some(job) = &self.job {
            job.request_cancel();
        }
    }

    pub fn poll(&mut self) {
        // Never block the UI for filesystem work. Do not start a successor
        // until the prior worker has actually finished, even after Clear.
        if !self
            .job
            .as_ref()
            .is_some_and(|job| job.worker.is_finished())
        {
            return;
        }
        let job = self.job.take().expect("finished job");
        let exited = job.worker.join().is_ok();
        if job.cancel.load(Ordering::Relaxed) {
            return;
        }
        match (exited, job.result.try_recv()) {
            (true, Ok(snapshot)) => self.displayed[Self::index(job.source)] = snapshot,
            _ => self.error = Some("The scan stopped before returning a result."),
        }
    }

    fn start(&mut self, source: Source, ctx: egui::Context) {
        let Some(home) = directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_owned()) else {
            self.error = Some("The user home directory is unavailable.");
            return;
        };
        self.start_with(source, ctx, move |flag| scan(&home, source, flag));
    }

    fn start_with(
        &mut self,
        source: Source,
        ctx: egui::Context,
        work: impl FnOnce(&AtomicBool) -> Option<Snapshot> + Send + 'static,
    ) {
        // Also guard the entry point when two UI events arrive in one frame.
        if self.job.is_some() {
            return;
        }
        self.displayed[Self::index(source)] = None;
        self.error = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (sender, result) = mpsc::sync_channel(1);
        let spawn = thread::Builder::new()
            .name("quotaops-token-scan".into())
            .spawn(move || {
                let _ = sender.try_send(work(&flag));
                ctx.request_repaint();
            });
        match spawn {
            Ok(worker) => {
                self.job = Some(ScanJob {
                    source,
                    cancel,
                    result,
                    worker,
                })
            }
            Err(_) => self.error = Some("The background scan could not start."),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, allow_scan: bool) {
        ui.heading("Token Analytics");
        ui.label("Locally observed · Not a provider billing total");
        ui.label("A scan reads the selected tool's local session logs. They may include prompts and responses. Only numeric totals and dates are shown; nothing is sent or saved by QuotaOps.");
        ui.horizontal_wrapped(|ui| {
            let can_start = allow_scan && self.job.is_none();
            for source in [Source::Claude, Source::Codex] {
                if ui
                    .add_enabled(
                        can_start,
                        egui::Button::new(format!("Scan {}", source.label())),
                    )
                    .clicked()
                {
                    self.start(source, ui.ctx().clone());
                }
            }
            if ui.button("Clear results / stop scan").clicked() {
                self.clear();
            }
        });
        if let Some(job) = &self.job {
            if job.cancel.load(Ordering::Relaxed) {
                ui.label("Stopping scan…");
            } else {
                ui.label(format!("Reading {} locally…", job.source.label()));
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        }
        if let Some(error) = self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        ui.horizontal_wrapped(|ui| {
            for (days, label) in [
                (0, "All time"),
                (1, "Today"),
                (7, "7 days"),
                (30, "30 days"),
            ] {
                ui.selectable_value(&mut self.days, days, label);
            }
        });
        let today = Local::now().date_naive();
        for source in [Source::Claude, Source::Codex] {
            let Some(snapshot) = &self.displayed[Self::index(source)] else {
                continue;
            };
            ui.group(|ui| {
                ui.strong(source.label());
                if !snapshot.available {
                    ui.label("No readable standard log directory found.");
                    return;
                }
                if snapshot.partial {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "Partial result: some log data could not be included.",
                    );
                }
                let t = if self.days == 0 {
                    snapshot.all_time
                } else {
                    snapshot.trailing_days(today, self.days)
                };
                ui.label(format!(
                    "{} total · {} input · {} output",
                    t.total, t.input, t.output
                ));
                let note = if source == Source::Codex {
                    " (included in input)"
                } else {
                    ""
                };
                ui.label(format!(
                    "{} cache read · {} cache write{}",
                    t.cache_read, t.cache_write, note
                ));
                ui.weak(format!("{} log files read", snapshot.files_read));
            });
        }
    }
}

impl Drop for TokenPanel {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            job.request_cancel();
            // The scanner is an in-process read-only thread. Close must not
            // stall if a filesystem read is blocked. Rust process exit ends
            // any still-running thread here; no subprocess is launched.
            if job.worker.is_finished() {
                let _ = job.worker.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    const WAIT: Duration = Duration::from_secs(5);

    fn finish(panel: &mut TokenPanel) {
        let by = Instant::now() + WAIT;
        while panel.job.is_some() {
            assert!(Instant::now() < by, "synthetic scan did not finish");
            panel.poll();
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn only_a_finished_uncanceled_scan_can_publish() {
        let mut panel = TokenPanel::default();
        let ctx = egui::Context::default();
        let (started, waiting) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        panel.start_with(Source::Codex, ctx.clone(), move |flag| {
            started.send(()).unwrap();
            resume.recv_timeout(WAIT).unwrap();
            assert!(flag.load(Ordering::Relaxed));
            Some(Snapshot::default())
        });
        waiting.recv_timeout(WAIT).unwrap();
        panel.clear();
        panel.start_with(Source::Claude, ctx.clone(), |_| {
            panic!("second scan started during stop")
        });
        assert!(panel.job.as_ref().unwrap().source == Source::Codex);
        release.send(()).unwrap();
        finish(&mut panel);
        assert!(panel.displayed.iter().all(Option::is_none));
        assert!(panel.error.is_none());
        panel.start_with(Source::Claude, ctx, |_| Some(Snapshot::default()));
        finish(&mut panel);
        assert!(panel.displayed[0].is_some());
        assert!(panel.displayed[1].is_none());
    }

    #[test]
    fn dropping_the_panel_signals_cancellation_without_waiting_for_io() {
        let mut panel = TokenPanel::default();
        let (started, waiting) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let (stopped, done) = mpsc::channel();
        panel.start_with(Source::Codex, egui::Context::default(), move |flag| {
            started.send(()).unwrap();
            // The simulated read does not finish until Drop has returned.
            let did_unblock = resume.recv_timeout(WAIT).is_ok();
            stopped
                .send((did_unblock, flag.load(Ordering::Relaxed)))
                .unwrap();
            None
        });
        waiting.recv_timeout(WAIT).unwrap();
        drop(panel);
        release.send(()).unwrap();
        assert_eq!(done.recv_timeout(WAIT).unwrap(), (true, true));
    }
}
