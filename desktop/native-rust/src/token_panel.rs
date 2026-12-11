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
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn poll(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        match job.result.try_recv() {
            Ok(snapshot) => {
                if !job.cancel.load(Ordering::Relaxed) {
                    self.displayed[Self::index(job.source)] = snapshot;
                }
                self.job = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                if !job.cancel.load(Ordering::Relaxed) {
                    self.error = Some("The scan stopped before returning a result.");
                }
                self.job = None;
            }
            Err(mpsc::TryRecvError::Empty) => (),
        }
    }

    fn start(&mut self, source: Source, ctx: egui::Context) {
        let Some(home) = directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_owned()) else {
            self.error = Some("The user home directory is unavailable.");
            return;
        };
        self.displayed[Self::index(source)] = None;
        self.error = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (sender, result) = mpsc::sync_channel(1);
        let spawn = thread::Builder::new()
            .name("quotaops-token-scan".into())
            .spawn(move || {
                let _ = sender.send(scan(&home, source, &flag));
                ctx.request_repaint();
            });
        if spawn.is_ok() {
            self.job = Some(ScanJob {
                source,
                cancel,
                result,
            });
        } else {
            self.error = Some("The background scan could not start.");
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
        self.clear();
    }
}
