//! Exercise the real panel and state saves via egui accessibility/input events,
//! without an OS window, external accounts, or actual accessibility clients.
use super::*;
use egui::accesskit::{Action, ActionRequest, Node, NodeId, Role};

struct Harness {
    ctx: egui::Context,
    app: Desktop,
    screen: Vec<(NodeId, Node)>,
    _state_dir: tempfile::TempDir,
}

impl Harness {
    fn new() -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let state_dir = tempfile::tempdir().unwrap();
        let mut h = Self {
            ctx,
            screen: Vec::new(),
            app: Desktop {
                state: State::default(),
                path: Some(state_dir.path().join("state-v1.json")),
                _lock: None,
                editor: None,
                confirm_delete: None,
                message: None,
                save_enabled: true,
                smoke: None,
                showing_tokens: false,
                showing_advisor: false,
                advisor_provider: Provider::Claude,
                advisor_task: Task::default(),
                tokens: token_panel::TokenPanel::default(),
            },
            _state_dir: state_dir,
        };
        h.frame(vec![]);
        h
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        let output = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(850.0, 620.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| self.app.render(ctx),
        );
        self.screen = output.platform_output.accesskit_update.unwrap().nodes;
    }

    fn node(&self, role: Role, label: &str) -> (NodeId, &Node) {
        let labelled = |node: &Node| {
            node.label() == Some(label)
                || node.labelled_by().iter().any(|id| {
                    self.screen
                        .iter()
                        .any(|(i, n)| i == id && node_text(n) == Some(label))
                })
        };
        let matching: Vec<_> = self
            .screen
            .iter()
            .filter(|(_, n)| n.role() == role && labelled(n))
            .collect();
        assert_eq!(
            matching.len(),
            1,
            "expected exactly one {role:?} labelled {label}"
        );
        (matching[0].0, &matching[0].1)
    }

    fn action(&mut self, role: Role, label: &str, action: Action) {
        let (target, node) = self.node(role, label);
        assert!(
            node.supports_action(action),
            "{label} does not expose {action:?}"
        );
        self.frame(vec![egui::Event::AccessKitActionRequest(ActionRequest {
            action,
            target,
            data: None,
        })]);
        // Some parts of the form switch after the previous tree is drawn.
        self.frame(vec![]);
    }

    fn click(&mut self, label: &str) {
        self.action(Role::Button, label, Action::Click);
    }

    fn type_at_end(&mut self, label: &str, text: &str) {
        self.action(Role::TextInput, label, Action::Focus);
        self.frame(vec![
            egui::Event::Key {
                key: egui::Key::End,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::Text(text.into()),
        ]);
    }

    fn load(&self) -> State {
        State::load(self.app.path.as_deref().unwrap()).unwrap()
    }
}

fn node_text(node: &Node) -> Option<&str> {
    node.label().or(node.value())
}

#[test]
fn manual_account_ui_saves_edits_and_requires_explicit_removal() {
    let mut h = Harness::new();
    h.click("Add manual account");
    assert!(h.node(Role::Button, "Add manual account").1.is_disabled());
    h.click("Save account");
    assert!(h.app.editor.is_some());
    assert!(!h.app.path.as_deref().unwrap().exists());
    h.type_at_end("Account label", "Synthetic account");
    h.click("Save account");
    let new = h.load().accounts.pop().unwrap();
    assert_eq!(new.label, "Synthetic account");
    h.click("Edit");
    h.type_at_end("Account label", " updated");
    h.click("Cancel");
    assert_eq!(h.load().accounts.as_slice(), std::slice::from_ref(&new));
    h.click("Edit");
    h.type_at_end("Account label", " updated");
    h.click("Save account");
    let updated = h.load().accounts.pop().unwrap();
    assert_eq!(updated.label, "Synthetic account updated");
    assert_eq!(updated.id, new.id);
    assert_eq!(updated.updated_at, new.updated_at);
    h.click("Remove…");
    assert_eq!(h.load().accounts.as_slice(), std::slice::from_ref(&updated));
    h.click("Keep account");
    assert_eq!(h.load().accounts, [updated]);
    h.click("Remove…");
    h.click("Confirm removal");
    assert!(h.load().accounts.is_empty());
}
