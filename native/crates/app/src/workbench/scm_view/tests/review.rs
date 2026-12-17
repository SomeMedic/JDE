//! Isolated Git repository, exposed through the same MainThreadSCM calls as the Git extension.
use super::*;
use crate::workbench::layout::Part;
use gpui::{Context, Window};
use std::path::PathBuf;

struct ReviewRepo {
    root: PathBuf,
    history: Vec<Value>,
}

impl ReviewRepo {
    fn git(&self, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .current_dir(&self.root)
            .env("GIT_CONFIG_GLOBAL", self.root.join(".git").join("empty-global"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .args(["-c", "user.name=Orbit", "-c", "user.email=orbit@example.invalid", "-c", "core.hooksPath=/dev/null", "-c", "commit.gpgSign=false", "-c", "gc.auto=0"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
    }

    fn new(root: PathBuf) -> Self {
        // Only a directory we created may be removed by ReviewRepo::drop.
        std::fs::create_dir(&root).unwrap();
        let mut repo = Self { root, history: Vec::new() };
        repo.git(&["init", "-q", "-b", "main"]);
        let code = |scale: usize| {
            format!(
                "use crate::physics::Vector3;\n\n#[derive(Debug, Clone)]\npub struct FlightPlan {{\n    pub target: Vector3,\n    pub tolerance: f64,\n}}\n\nimpl FlightPlan {{\n    pub fn next_burn(&self, position: Vector3) -> Option<Vector3> {{\n        let offset = self.target - position;\n        let distance = offset.length();\n        if distance < self.tolerance {{ return None; }}\n\n        let direction = offset.normalize();\n        let thrust = {scale}.0;\n        Some(direction * thrust)\n    }}\n}}\n"
            )
        };
        std::fs::write(repo.root.join("telemetry.rs"), "pub const INTERVAL: usize = 1;\n").unwrap();
        for n in 1..=8 {
            std::fs::write(repo.root.join("flight.rs"), code(n)).unwrap();
            repo.git(&["add", "flight.rs", "telemetry.rs"]);
            repo.git(&["commit", "-qm", &format!("Tune orbital impulse · {n}")]);
        }
        let log = repo.git(&["log", "--format=%H%x09%P%x09%an%x09%s"]);
        for line in log.lines() {
            let fields: Vec<_> = line.split('\t').collect();
            let parents: Vec<_> = fields[1].split_whitespace().collect();
            repo.history.push(json!({"id":fields[0],"parentIds":parents,"displayId":&fields[0][..7],"author":fields[2],"subject":fields[3]}));
        }
        std::fs::write(repo.root.join("telemetry.rs"), "pub const INTERVAL: usize = 2;\n").unwrap();
        repo.git(&["add", "telemetry.rs"]);
        std::fs::write(repo.root.join("flight.rs"), code(9).replace("distance < self.tolerance", "distance <= self.tolerance")).unwrap();
        // Keep the comparison snapshots outside the tracked work tree.
        std::fs::create_dir(repo.root.join(".git/current")).unwrap();
        std::fs::create_dir(repo.root.join(".git/previous")).unwrap();
        for (reference, name) in [("HEAD:flight.rs", "current/flight.rs"), ("HEAD^:flight.rs", "previous/flight.rs")] {
            std::fs::write(repo.root.join(".git").join(name), format!("{}\n", repo.git(&["show", reference]))).unwrap();
        }
        assert_eq!(repo.git(&["status", "--porcelain"]), " M flight.rs\nM  telemetry.rs");
        repo
    }

    fn uri(&self, name: &str) -> Value {
        json!({"scheme":"file","path":self.root.join(name)})
    }

    fn answer_changes(&self, rx: &Receiver<HostMessage>) {
        let changes = json!([{"uri":self.uri("flight.rs"),"originalUri":self.uri(".git/previous/flight.rs"),"modifiedUri":self.uri(".git/current/flight.rs")}]);
        let [args] = answer(rx, [("$provideHistoryItemChanges", changes)]);
        assert_eq!(args[0], json!(0));
        assert_eq!(args[1], self.history[0]["id"]);
        assert_eq!(args[2], self.history[1]["id"]);
    }

    fn provide(&self, wb: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>) {
        if wb.scm.model.provider(0).is_some() {
            drop(wb.handle_scm_request("$unregisterSourceControl", &[json!(0)], window, cx));
        }
        drop(wb.handle_scm_request("$registerSourceControl", &register(0, &self.root.to_string_lossy()), window, cx));
        let raw = |n: u64, name: &str| json!([n, self.uri(name), [null, null], "Modified", false, false, "", null, null, null]);
        let groups = json!([[1, "index", "Staged Changes", {}, false], [2, "workingTree", "Changes", {}, false]]);
        let changes = json!([[1, [[0, 0, [raw(10, "telemetry.rs")]]]], [2, [[0, 0, [raw(20, "flight.rs")]]]]]);
        drop(wb.handle_scm_request("$registerGroups", &[json!(0), groups, changes], window, cx));
        let button = json!({"command":{"id":"git.commit","title":super::super::review::label("$(check) Commit","$(check) Создать коммит")},"enabled":true});
        drop(wb.handle_scm_request("$updateSourceControl", &[json!(0), json!({"count":2,"hasHistoryProvider":true,"actionButton":button})], window, cx));
        drop(wb.handle_scm_request("$onDidChangeHistoryProviderCurrentHistoryItemRefs", &[json!(0), json!({"id":"refs/heads/main","name":"main","revision":self.history[0]["id"]})], window, cx));
        drop(wb.execute_command("workbench.view.scm", vec![], window, cx));
        wb.set_part_hidden(Part::SideBar, false, cx);
        wb.set_part_hidden(Part::Panel, false, cx);
        wb.edit_scm_input(|input| input.set_value("Tune orbital impulse".into()), window, cx);
        wb.scm.selected = Some((0, 2, Some(20)));
        drop(wb.execute_command("_workbench.diff", vec![self.uri(".git/current/flight.rs"), self.uri("flight.rs"), json!("flight.rs")], window, cx));
        wb.layout_view_panes(f32::from(window.viewport_size().height), cx);
        wb.update_scm_graph(cx);
        assert!(wb.scm_graph.loaded_for.is_some(), "the test provider owns the graph before its first reply");
        cx.notify();
    }
}

impl Drop for ReviewRepo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[gpui::test]
fn scm_preview_modes_keep_live_repo_and_editor_state(cx: &mut TestAppContext) {
    let repo = ReviewRepo::new(std::env::temp_dir().join(format!("jde-review-{}", exthost::main_thread_storage::generate_uuid())));
    let index = || std::fs::read(repo.root.join(".git/index")).unwrap();
    let before = index();
    let (wb, receiver, cx) = workbench_in("scm-review", cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
    wb.update_in(cx, |wb, window, cx| repo.provide(wb, window, cx));
    cx.run_until_parked();
    answer(&receiver, [("$provideHistoryItems", json!(repo.history))]);
    cx.run_until_parked();
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| drop(window.draw(cx)));
    };
    draw(cx);
    assert!(cx.debug_bounds("scm-list").is_some());
    assert!(cx.debug_bounds("scm-review-item-5").is_some());
    assert!(cx.debug_bounds("scm-review-item-6").is_none());
    for panel in [true, false] {
        wb.update(cx, |wb, cx| wb.set_part_hidden(Part::Panel, !panel, cx));
        for (cmd, selector) in [("jde.scm.wide", "scm-review-footer"), ("jde.scm.history", "scm-full-history"), ("jde.scm.changes", "scm-list")] {
            wb.update_in(cx, |wb, window, cx| drop(wb.execute_command(cmd, vec![], window, cx)));
            if cmd == "jde.scm.history" {
                repo.answer_changes(&receiver);
            }
            draw(cx);
            assert!(cx.debug_bounds(selector).is_some(), "{cmd} missing {selector}");
            wb.read_with(cx, |wb, _| {
                let p = wb.scm.model.provider(0).unwrap();
                assert_eq!(p.input.value, "Tune orbital impulse");
                assert_eq!(p.groups[0].resources[0].handle, 10);
                assert_eq!(wb.scm.selected, Some((0, 2, Some(20))));
                assert_eq!(wb.is_part_visible(Part::Panel), panel);
                assert_eq!(wb.is_part_visible(Part::SideBar), cmd != "jde.scm.wide");
                assert_eq!(wb.scm_graph.view_models.len(), 8);
                if cmd == "jde.scm.history" {
                    let input = wb.editors.active_multi_diff().expect("the history item opens its parent comparison");
                    assert_eq!(input.files.len(), 1);
                }
            });
            assert_eq!(index(), before);
        }
    }
    wb.update_in(cx, |wb, window, cx| {
        drop(wb.execute_command("jde.scm.wide", vec![], window, cx));
        drop(wb.handle_scm_request("$unregisterSourceControl", &[json!(0)], window, cx));
    });
    draw(cx);
    wb.read_with(cx, |wb, _| assert!(wb.is_part_visible(Part::SideBar) && !wb.scm_wide()));
    assert_eq!(repo.git(&["status", "--porcelain"]), " M flight.rs\nM  telemetry.rs");
}

#[cfg(feature = "screenshot")]
thread_local! { static CAPTURE_REPO: std::cell::RefCell<Option<ReviewRepo>> = const { std::cell::RefCell::new(None) }; }

#[cfg(feature = "screenshot")]
impl Workbench {
    pub(in crate::workbench) fn capture_scm_stage(&mut self, mode: &str, window: &mut Window, cx: &mut Context<Self>) {
        match mode {
            "changes" => {
                CAPTURE_REPO.with(|r| drop(r.take()));
                let folder = PathBuf::from(std::env::var_os("JDE_TEST_FRAMES").unwrap()).join("Orbit");
                let repo = ReviewRepo::new(folder.join("navigation"));
                drop(self.execute_command("workbench.action.joinAllGroups", vec![], window, cx));
                repo.provide(self, window, cx);
                self.add_scm_graph_page(&json!(repo.history), None);
                CAPTURE_REPO.with(|r| r.replace(Some(repo)));
            }
            "wide" => drop(self.execute_command("jde.scm.wide", vec![], window, cx)),
            "history" => {
                // Drive the real history resolver. A parallel _workbench.diff lost the race
                // against an empty provider reply and left a blank multi-diff in the capture.
                let (sender, receiver) = std::sync::mpsc::channel();
                let host = std::mem::replace(&mut self.host, HostSync::new(sender));
                drop(self.execute_command("jde.scm.history", vec![], window, cx));
                self.host = host;
                CAPTURE_REPO.with(|r| r.borrow().as_ref().unwrap().answer_changes(&receiver));
            }
            _ => panic!("unknown SCM frame"),
        }
        cx.notify();
    }
}
