mod token_panel;

use chrono::{SecondsFormat, Utc};
use eframe::egui;
use quotaops_native::advisor::{Task, advise};
use quotaops_native::{
    Account, MAX_WINDOWS, Provider, State, Window, WindowState, bounded_read, countdown,
    recommended, status, window_state,
};
use std::{
    cell::Cell,
    error::Error,
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

struct Editor {
    account: Account,
    resets: Vec<String>,
    confirmed_reading: bool,
}

impl Editor {
    fn new() -> Self {
        let windows = [("five-hour", "5-hour"), ("weekly", "Weekly")]
            .into_iter()
            .map(|(id, label)| Window {
                id: id.into(),
                label: label.into(),
                used_percent: 0.0,
                reset_at: None,
            })
            .collect();
        Self {
            account: Account {
                id: uuid::Uuid::new_v4().to_string(),
                label: String::new(),
                provider: Provider::Claude,
                plan: "Manual".into(),
                windows,
                updated_at: timestamp(),
            },
            resets: vec![String::new(); 2],
            confirmed_reading: false,
        }
    }

    fn from_account(account: &Account) -> Self {
        Self {
            account: account.clone(),
            confirmed_reading: false,
            resets: account
                .windows
                .iter()
                .map(|w| w.reset_at.clone().unwrap_or_default())
                .collect(),
        }
    }

    fn snapshot(&self) -> Account {
        let mut a = self.account.clone();
        a.label = a.label.trim().into();
        a.plan = a.plan.trim().into();
        for (window, reset) in a.windows.iter_mut().zip(&self.resets) {
            let reset = reset.trim();
            window.reset_at = (!reset.is_empty()).then(|| reset.into());
        }
        if self.confirmed_reading {
            a.updated_at = timestamp();
        }
        a
    }
}

fn timestamp() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

struct Smoke {
    frames: u8,
    completed: Rc<Cell<bool>>,
    measure_idle: bool,
    idle_until: Option<Instant>,
}

struct Desktop {
    state: State,
    path: Option<PathBuf>,
    _lock: Option<File>,
    editor: Option<Editor>,
    confirm_delete: Option<String>,
    message: Option<String>,
    save_enabled: bool,
    smoke: Option<Smoke>,
    showing_tokens: bool,
    showing_advisor: bool,
    advisor_provider: Provider,
    advisor_task: Task,
    tokens: token_panel::TokenPanel,
}

impl Desktop {
    fn commit(&mut self, next: State) -> bool {
        let Some(path) = self.path.as_deref().filter(|_| self.save_enabled) else {
            return false;
        };
        match next.save(path) {
            Ok(()) => {
                self.state = next;
                self.message = None;
                true
            }
            Err(error) => {
                self.message = Some(error.to_string());
                false
            }
        }
    }
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render(ctx);
    }
}

impl Desktop {
    fn render(&mut self, ctx: &egui::Context) {
        self.tokens.poll();
        let now = Utc::now();
        if let Some(smoke) = &mut self.smoke {
            self.showing_tokens = smoke.frames == 2;
            self.showing_advisor = smoke.frames == 1;
            if smoke.frames == 0 {
                smoke.completed.set(true);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if smoke.measure_idle && smoke.frames == 3 {
                // Capacity has rendered in the preceding frame. Keep the
                // same view without the smoke test's usual 100 ms redraws.
                let start = Instant::now();
                let until = *smoke.idle_until.get_or_insert_with(|| {
                    println!("QuotaOps synthetic idle ready");
                    start + Duration::from_secs(8)
                });
                if let Some(remaining) =
                    until.checked_duration_since(start).filter(|d| !d.is_zero())
                {
                    ctx.request_repaint_after(remaining);
                } else {
                    smoke.frames -= 1;
                    ctx.request_repaint();
                }
            } else {
                smoke.frames -= 1;
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        } else if !self.showing_tokens
            && self.editor.is_none()
            && let Some(delay) = quotaops_native::next_countdown_update(&self.state.accounts, now)
        {
            ctx.request_repaint_after(delay);
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("QuotaOps");
                ui.label("Native preview");
                if self.editor.is_none() {
                    if ui
                        .selectable_label(!self.showing_tokens && !self.showing_advisor, "Capacity")
                        .clicked()
                    {
                        self.showing_tokens = false;
                        self.showing_advisor = false;
                    }
                    if ui
                        .selectable_label(self.showing_tokens, "Token Analytics")
                        .clicked()
                    {
                        self.showing_tokens = true;
                        self.showing_advisor = false;
                    }
                    if ui
                        .selectable_label(self.showing_advisor, "Smart Advisor")
                        .clicked()
                    {
                        self.showing_tokens = false;
                        self.showing_advisor = true;
                    }
                }
                if ui
                    .add_enabled(
                        self.save_enabled
                            && self.editor.is_none()
                            && !self.showing_tokens
                            && !self.showing_advisor,
                        egui::Button::new("Add manual account"),
                    )
                    .clicked()
                {
                    self.editor = Some(Editor::new());
                    self.confirm_delete = None;
                }
                if ui
                    .add_enabled(
                        self.save_enabled,
                        egui::Button::new(if self.state.dark {
                            "Light theme"
                        } else {
                            "Dark theme"
                        }),
                    )
                    .clicked()
                {
                    let mut next = self.state.clone();
                    next.dark = !next.dark;
                    if self.commit(next) {
                        ctx.set_visuals(if self.state.dark {
                            egui::Visuals::dark()
                        } else {
                            egui::Visuals::light()
                        });
                    }
                }
            });
            ui.label("Manual quotas · Local only · No provider connections");
            if let Some(message) = &self.message {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                if self.showing_tokens {
                    self.tokens.show(ui, self.smoke.is_none());
                } else if self.showing_advisor {
                    self.advisor(ui, now);
                } else if self.editor.is_some() {
                    self.edit(ui);
                } else {
                    if let Some(a) = recommended(&self.state.accounts, now) {
                        ui.label(
                            egui::RichText::new(format!("Best available: {}", a.label)).strong(),
                        );
                        ui.add_space(8.0);
                    }
                    if self.state.accounts.is_empty() {
                        ui.label("Add a manual account to track capacity and reset times.");
                    }
                    let mut edit = None;
                    let mut remove = None;
                    for a in &self.state.accounts {
                        ui.push_id(&a.id, |ui| {
                            ui.group(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(egui::RichText::new(&a.label).strong());
                                    ui.label(format!(
                                        "{} · {} · {}",
                                        a.provider.label(),
                                        a.plan,
                                        status(a, now).label()
                                    ));
                                    if ui
                                        .add_enabled(self.save_enabled, egui::Button::new("Edit"))
                                        .clicked()
                                    {
                                        edit = Some(Editor::from_account(a));
                                    }
                                    if ui
                                        .add_enabled(
                                            self.save_enabled,
                                            egui::Button::new("Remove…"),
                                        )
                                        .clicked()
                                    {
                                        self.confirm_delete = Some(a.id.clone());
                                    }
                                });
                                if self.confirm_delete.as_ref() == Some(&a.id) {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("Remove this account from the native preview?");
                                        if ui.button("Keep account").clicked() {
                                            self.confirm_delete = None;
                                        }
                                        if ui.button("Confirm removal").clicked() {
                                            remove = Some(a.id.clone());
                                        }
                                    });
                                }
                                for w in &a.windows {
                                    let label = match w.id.as_str() {
                                        "five-hour" => "5-hour",
                                        "weekly" => "Weekly",
                                        _ => &w.label,
                                    };
                                    let used = if w.used_percent < 100.0 && w.used_percent >= 99.95
                                    {
                                        "<100%".to_owned()
                                    } else {
                                        format!("{:.1}%", w.used_percent)
                                    };
                                    let state = window_state(w, now);
                                    match state {
                                        WindowState::RefreshRequired => {
                                            ui.label(format!("{label} · Reset due · Refresh required (last reading: {used})"));
                                        }
                                        WindowState::Unknown => {
                                            ui.label(format!("{label} · Reset unknown (last reading: {used})"));
                                        }
                                        _ => {
                                            let constraint = if state == WindowState::Exhausted {
                                                " · At limit"
                                            } else {
                                                ""
                                            };
                                            ui.label(format!(
                                                "{label}{constraint} · {} until reset",
                                                countdown(w.reset_at.as_deref(), now)
                                            ));
                                            ui.add(
                                                egui::ProgressBar::new((w.used_percent / 100.0) as f32)
                                                    .text(used),
                                            );
                                        }
                                    }
                                }
                            });
                        });
                        ui.add_space(8.0);
                    }
                    if let Some(editor) = edit {
                        self.editor = Some(editor);
                        self.confirm_delete = None;
                    }
                    if let Some(id) = remove {
                        let mut next = self.state.clone();
                        next.accounts.retain(|a| a.id != id);
                        if self.commit(next) {
                            self.confirm_delete = None;
                        }
                    }
                }
            });
        });
    }
}

impl Desktop {
    fn advisor(&mut self, ui: &mut egui::Ui, now: chrono::DateTime<Utc>) {
        ui.heading("Smart Advisor");
        ui.label(
            "Based on manually confirmed quota readings. Does not forecast future consumption.",
        );
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_label("Advisor provider")
                .selected_text(self.advisor_provider.label())
                .show_ui(ui, |ui| {
                    for p in [Provider::Claude, Provider::OpenAi, Provider::Google] {
                        ui.selectable_value(&mut self.advisor_provider, p, p.label());
                    }
                });
            egui::ComboBox::from_label("Task")
                .selected_text(self.advisor_task.label())
                .show_ui(ui, |ui| {
                    for t in [Task::Quick, Task::Coding, Task::Heavy] {
                        ui.selectable_value(&mut self.advisor_task, t, t.label());
                    }
                });
        });
        let advice = advise(
            &self.state.accounts,
            self.advisor_provider,
            self.advisor_task,
            now,
        );
        if let Some(a) = advice.recommended {
            ui.strong(format!("Recommended: {}", a.label));
        } else {
            ui.strong("No verified fit for this task.");
        }
        ui.label(format!(
            "Required reserve in every quota window: {}%",
            self.advisor_task.reserve()
        ));
        if let Some((a, reset)) = advice.upcoming_reset {
            ui.label(format!(
                "{}: next useful reset at {} (refresh after reset)",
                a.label,
                reset.with_timezone(&chrono::Local).format("%H:%M %Z")
            ));
        }
        for c in advice.candidates {
            ui.label(format!(
                "{} · {:.1}% minimum headroom · {}",
                c.account.label,
                c.headroom,
                if c.fit {
                    "Fits reserve"
                } else {
                    "Below reserve"
                }
            ));
        }
        for (a, why) in advice.excluded {
            ui.label(format!("{} · {}", a.label, why.label()));
        }
        if !self.state.accounts.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_secs(30));
        }
    }

    fn edit(&mut self, ui: &mut egui::Ui) {
        let editor = self.editor.as_mut().expect("editor open");
        ui.heading("Manual account");
        ui.label("Saved only on this device. This form does not sign in or verify an email.");
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Account label");
            ui.add(egui::TextEdit::singleline(&mut editor.account.label).char_limit(120))
                .labelled_by(label.id);
        });
        egui::ComboBox::from_label("Provider")
            .selected_text(editor.account.provider.label())
            .show_ui(ui, |ui| {
                for p in [Provider::Claude, Provider::OpenAi, Provider::Google] {
                    ui.selectable_value(&mut editor.account.provider, p, p.label());
                }
            });
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Plan");
            ui.add(egui::TextEdit::singleline(&mut editor.account.plan).char_limit(120))
                .labelled_by(label.id);
        });
        let mut remove = None;
        for (i, (w, reset)) in editor
            .account
            .windows
            .iter_mut()
            .zip(&mut editor.resets)
            .enumerate()
        {
            ui.push_id(&w.id, |ui| {
                ui.group(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        let label = ui.label("Window label");
                        ui.add(egui::TextEdit::singleline(&mut w.label).char_limit(120))
                            .labelled_by(label.id);
                        ui.add(
                            egui::DragValue::new(&mut w.used_percent)
                                .range(0.0..=100.0)
                                .speed(0.1)
                                .suffix("% used"),
                        );
                        if ui.button("Remove window").clicked() {
                            remove = Some(i);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        let label = ui.label("Reset (RFC 3339, optional)");
                        ui.add(
                            egui::TextEdit::singleline(reset)
                                .char_limit(48)
                                .hint_text("2027-01-03T18:00:00+02:00"),
                        )
                        .labelled_by(label.id);
                    });
                });
            });
        }
        if let Some(i) = remove {
            editor.account.windows.remove(i);
            editor.resets.remove(i);
        }
        if ui
            .add_enabled(
                editor.account.windows.len() < MAX_WINDOWS,
                egui::Button::new("Add quota window"),
            )
            .clicked()
        {
            editor.account.windows.push(Window {
                id: uuid::Uuid::new_v4().to_string(),
                label: "Custom".into(),
                used_percent: 0.0,
                reset_at: None,
            });
            editor.resets.push(String::new());
        }
        ui.checkbox(
            &mut editor.confirmed_reading,
            "I verified these quota readings now",
        );
        let (mut save, mut cancel) = (false, false);
        ui.horizontal(|ui| {
            save = ui.button("Save account").clicked();
            cancel = ui.button("Cancel").clicked();
        });
        if cancel {
            self.editor = None;
            self.message = None;
        } else if save {
            let account = editor.snapshot();
            let mut next = self.state.clone();
            if let Some(row) = next.accounts.iter_mut().find(|a| a.id == account.id) {
                let readings_changed = row.provider != account.provider
                    || row.plan != account.plan
                    || row.windows.len() != account.windows.len()
                    || row.windows.iter().zip(&account.windows).any(|(old, new)| {
                        old.id != new.id
                            || old.used_percent != new.used_percent
                            || old.reset_at != new.reset_at
                    });
                if readings_changed && !editor.confirmed_reading {
                    self.message =
                        Some("Confirm these quota readings before saving changes.".into());
                    return;
                }
                *row = account;
            } else if editor.confirmed_reading
                || account
                    .windows
                    .iter()
                    .all(|w| w.used_percent == 0.0 && w.reset_at.is_none())
            {
                next.accounts.push(account);
            } else {
                self.message = Some("Confirm these quota readings before saving changes.".into());
                return;
            }
            if self.commit(next) {
                self.editor = None;
            }
        }
    }
}

fn acquire_lock(path: &Path) -> Result<File, Box<dyn Error>> {
    fs::create_dir_all(path)?;
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.join("state.lock"))?;
    f.try_lock().map_err(|error| {
        format!(
            "Cannot lock native state. Close other QuotaOps Native instances and try again: {error}"
        )
    })?;
    Ok(f)
}

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let measure_idle = args.len() == 1 && args[0] == "--smoke-measure-idle";
    let smoke = measure_idle || (args.len() == 1 && args[0] == "--smoke");
    let import = args.len() == 2 && args[0] == "--import-manual";
    if !args.is_empty() && !smoke && !import {
        return Err(
            "Usage: quotaops-native [--smoke | --smoke-measure-idle | --import-manual FILE]".into(),
        );
    }
    let (path, lock) = if smoke {
        (None, None)
    } else {
        // The installer fixture binary is compiled separately in disposable CI.
        // Its absolute state root is baked in, never accepted at runtime.
        let dir = if let Some(fixture_dir) = option_env!("QUOTAOPS_CI_INSTALL_TEST_STATE") {
            if !import || !Path::new(fixture_dir).is_absolute() {
                return Err("Installer fixture supports only synthetic import or smoke".into());
            }
            PathBuf::from(fixture_dir)
        } else {
            directories::ProjectDirs::from("gr", "So Homely", "QuotaOps Native")
                .ok_or("No per-user state directory")?
                .data_local_dir()
                .to_owned()
        };
        (Some(dir.join("state-v1.json")), Some(acquire_lock(&dir)?))
    };
    if import {
        let path = path.as_deref().expect("import has a state path");
        let mut state = State::load(path)?;
        let (added, skipped) = state.import_manual(&bounded_read(Path::new(&args[1]))?)?;
        state.save(path)?;
        println!(
            "Imported {added} manual account(s); skipped {skipped} collector or duplicate row(s)."
        );
        return Ok(());
    }

    let (mut state, message) = match path.as_deref().map(State::load).transpose() {
        Ok(state) => (state.unwrap_or_default(), None),
        Err(error) => (
            State::default(),
            Some(format!("State not changed; saving is disabled: {error}")),
        ),
    };
    if smoke {
        let mut a = Editor::new().account;
        a.label = "Synthetic smoke account".into();
        let now = Utc::now();
        for (window, reset) in a.windows.iter_mut().zip([
            now - chrono::TimeDelta::minutes(1),
            now + chrono::TimeDelta::days(1),
        ]) {
            window.used_percent = 100.0;
            window.reset_at = Some(reset.to_rfc3339());
        }
        state.accounts.push(a);
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([850.0, 620.0])
            .with_min_inner_size([380.0, 360.0]),
        ..Default::default()
    };
    let smoke_completed = smoke.then(|| Rc::new(Cell::new(false)));
    let completion_for_window = smoke_completed.clone();
    eframe::run_native(
        "QuotaOps Native",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(if state.dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            Ok(Box::new(Desktop {
                state,
                path,
                _lock: lock,
                editor: None,
                confirm_delete: None,
                save_enabled: message.is_none() && !smoke,
                message,
                smoke: completion_for_window.map(|completed| Smoke {
                    frames: 4,
                    completed,
                    measure_idle,
                    idle_until: None,
                }),
                showing_tokens: false,
                showing_advisor: false,
                advisor_provider: Provider::Claude,
                advisor_task: Task::default(),
                tokens: token_panel::TokenPanel::default(),
            }))
        }),
    )?;
    if let Some(completed) = smoke_completed {
        if !completed.get() {
            return Err("Smoke window closed before exercising all synthetic views".into());
        }
        println!("Native GUI smoke passed: Capacity, Token Analytics, Smart Advisor; clean exit.");
    }
    Ok(())
}

#[cfg(test)]
mod account_ui_tests;

fn main() -> std::process::ExitCode {
    if let Err(error) = run() {
        eprintln!("QuotaOps Native: {error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
