//! Ported from platform/keybinding/test/common/abstractKeybindingService.test.ts: `_doDispatch` through the workbench's
//! window-level key listener. Keys are user settings strings; `shouldPreventDefault` is not observable from a GPUI
//! keystroke interceptor, so the cases check the commands run and the status messages.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::Value;

use crate::commands::Outcome;
use crate::contextkey::Expr;
use crate::host_sync::HostSync;
use crate::keybindings::{Item, parse_keybinding};
use crate::languages::Languages;
use crate::theme::load_theme;
use crate::workbench::Workbench;

type Calls = Rc<RefCell<Vec<(String, Vec<Value>)>>>;

fn kb_item(keybinding: &str, command: &str, when: Option<&str>) -> Item {
    Item::new(parse_keybinding(keybinding), command, None, when.map(|when| Expr::deserialize(when).unwrap()), true)
}

/// A workbench whose only keybindings are `items`, with every command they name recording its calls.
fn workbench_with(items: Vec<Item>, cx: &mut TestAppContext) -> (Entity<Workbench>, &mut VisualTestContext, Calls) {
    let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
    let themes = exthost::scan::scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap();
    let theme = load_theme(&[themes], "Dark Modern").unwrap();
    let calls: Calls = Rc::default();
    let (workbench, cx) = cx.add_window_view(|_, cx| {
        let mut workbench = Workbench::new(theme, app_root.clone(), None, Languages::new(&[]), crate::default_settings(), HostSync::new(std::sync::mpsc::channel().0), cx);
        for id in items.iter().map(|item| item.command.clone()).filter(|id| !id.is_empty()) {
            let calls = calls.clone();
            workbench.commands.register(id.clone(), move |_, args, _, _| {
                calls.borrow_mut().push((id.clone(), args));
                Outcome::done()
            });
        }
        workbench.set_default_keybindings(items);
        workbench.set_user_keybindings(Vec::new());
        workbench
    });
    (workbench, cx, calls)
}

/// Presses `key` and returns the commands it ran, the chord status and the status bar message after it.
fn press(workbench: &Entity<Workbench>, key: &str, cx: &mut VisualTestContext, calls: &Calls) -> (Vec<String>, Option<String>, Option<String>) {
    workbench.update_in(cx, |workbench, window, cx| workbench.dispatch_key(&crate::parse_keystroke(key).unwrap(), window, cx));
    cx.run_until_parked();
    let ran = calls.borrow_mut().drain(..).map(|(id, _)| id).collect();
    workbench.read_with(cx, |workbench, _| (ran, workbench.chord_status(), workbench.status_message.as_ref().map(|(message, _)| message.clone())))
}

fn set_context(workbench: &Entity<Workbench>, key: &str, value: Option<bool>, cx: &mut VisualTestContext) {
    workbench.update(cx, |workbench, _| match value {
        Some(value) => drop(workbench.context_keys.insert(key.to_string(), Value::Bool(value))),
        None => drop(workbench.context_keys.remove(key)),
    });
}

/// `cmd` is the Windows key outside macOS, so the labels follow the OS.
fn key_label(keybinding: &str) -> String {
    crate::keybindings::label(&parse_keybinding(keybinding))
}

fn waiting() -> String {
    format!("({}) was pressed. Waiting for second key of chord...", key_label("cmd+k"))
}

#[cfg(feature = "jde-preview")]
#[gpui::test]
fn terminal_shortcuts_update_actions_and_hints_after_rebinding(cx: &mut TestAppContext) {
    use crate::keybindings::{default_keybindings, primary_keys};
    use gpui::{Modifiers, point, px, size};
    const TOGGLE: &str = "workbench.action.terminal.toggleTerminal";
    const NEW: &str = "workbench.action.terminal.new";
    let (workbench, cx, calls) = workbench_with(Vec::new(), cx);
    workbench.update(cx, |w, _| {
        w.set_default_keybindings(default_keybindings(&[]));
        w.set_user_keybindings(Vec::new());
    });
    cx.simulate_resize(size(px(1440.), px(900.)));
    let check = |key: &str, visible: bool, groups: usize, cx: &mut VisualTestContext| {
        press(&workbench, key, cx, &calls);
        workbench.read_with(cx, |w, _| {
            assert_eq!(w.terminal_view_visible(), visible, "{key}");
            assert_eq!(w.terminal_view.group_instances().len(), groups, "{key}");
        });
    };
    let hints = |toggle: &str, new: &str, cx: &mut VisualTestContext| {
        workbench.update_in(cx, |w, window, _| {
            let context = w.key_context(window);
            assert_eq!(w.menubar(window).keybindings.get(TOGGLE), Some(&parse_keybinding(toggle)));
            for (command, key) in [
                (TOGGLE, toggle.to_owned()),
                (NEW, new.to_owned()),
                ("workbench.action.togglePanel", primary_keys("secondary-j")),
                ("workbench.action.showCommands", primary_keys("secondary-shift-p")),
                ("workbench.action.quickOpen", primary_keys("secondary-p")),
            ] {
                let binding = w.keybindings.resolver.lookup_primary_keybinding(command, &context).unwrap();
                assert_eq!(binding.keybinding, parse_keybinding(&key), "{command}");
            }
        });
        let button = cx.debug_bounds("terminal-new").unwrap().center();
        cx.simulate_mouse_move(button, None, Modifiers::none());
        cx.executor().advance_clock(std::time::Duration::from_millis(1500));
        cx.run_until_parked();
        let hint = format!("{} ({})", crate::nls::tr("Create New Terminal"), key_label(new));
        workbench.read_with(cx, |w, _| assert_eq!(w.hovers.shown_text(), Some(hint.as_str())));
        cx.simulate_mouse_move(point(px(300.), px(300.)), None, Modifiers::none());
        cx.run_until_parked();
    };
    check("ctrl-`", true, 1, cx);
    hints("ctrl+`", "ctrl+shift+`", cx);
    check("ctrl-shift-`", true, 2, cx);
    workbench.update_in(cx, |w, window, cx| window.focus(&w.editor_focus, cx));
    check("ctrl-`", false, 2, cx);
    check(&primary_keys("secondary-j"), true, 2, cx);
    workbench.update(cx, |w, _| {
        let user = |key, command: &str| Item::new(parse_keybinding(key), command, None, None, false);
        w.set_user_keybindings(vec![
            user("ctrl+`", &format!("-{TOGGLE}")),
            user("ctrl+shift+`", &format!("-{NEW}")),
            user("ctrl+u", TOGGLE),
            user("ctrl+shift+u", NEW),
        ]);
    });
    check("ctrl-`", true, 2, cx);
    check("ctrl-shift-`", true, 2, cx);
    hints("ctrl+u", "ctrl+shift+u", cx);
    check("ctrl-u", false, 2, cx);
    check("ctrl-u", true, 2, cx);
    check("ctrl-shift-u", true, 3, cx);
    check("ctrl-u", false, 3, cx);
}

#[gpui::test]
fn a_single_chord_keybinding_is_dispatched(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("cmd+k", "myCommand", None)], cx);
    assert_eq!(press(&workbench, "cmd-k", cx, &calls), (vec!["myCommand".into()], None, None));
}

#[gpui::test]
fn a_multi_chord_keybinding_is_dispatched(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("cmd+k cmd+i", "myCommand", None)], cx);
    assert_eq!(press(&workbench, "cmd-k", cx, &calls), (vec![], Some(waiting()), None));
    assert_eq!(press(&workbench, "cmd-i", cx, &calls), (vec!["myCommand".into()], None, None));
}

#[gpui::test]
fn a_single_chord_keybinding_with_an_empty_command_unbinds_it(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("cmd+k", "myCommand", None), kb_item("cmd+k", "", None)], cx);
    assert_eq!(press(&workbench, "cmd-k", cx, &calls), (vec![], None, None));
}

#[gpui::test]
fn a_multi_chord_keybinding_with_an_empty_command_is_not_a_command(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("cmd+k cmd+i", "myCommand", None), kb_item("cmd+k cmd+i", "", None)], cx);
    assert_eq!(press(&workbench, "cmd-k", cx, &calls), (vec![], Some(waiting()), None));
    assert_eq!(press(&workbench, "cmd-i", cx, &calls), (vec![], None, Some(format!("The key combination ({}, {}) is not a command.", key_label("cmd+k"), key_label("cmd+i")))));
}

#[gpui::test]
fn issue_16498_chord_mode_is_quit_for_invalid_chords(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("cmd+k cmd+x", "chordCommand", None), kb_item("backspace", "simpleCommand", None)], cx);
    assert_eq!(press(&workbench, "cmd-k", cx, &calls), (vec![], Some(waiting()), None));
    assert_eq!(press(&workbench, "backspace", cx, &calls), (vec![], None, Some(format!("The key combination ({}, Backspace) is not a command.", key_label("cmd+k")))));
    assert_eq!(press(&workbench, "backspace", cx, &calls).0, ["simpleCommand"]);
}

#[gpui::test]
fn keybindings_are_not_dispatched_while_an_ime_composition_is_in_progress(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("cmd+k", "myCommand", None)], cx);
    workbench.update(cx, |workbench, _| workbench.marked_text = Some(0..1));
    assert_eq!(press(&workbench, "cmd-k", cx, &calls), (vec![], None, None));
    workbench.update(cx, |workbench, _| workbench.marked_text = None);
    assert_eq!(press(&workbench, "cmd-k", cx, &calls).0, ["myCommand"]);
}

#[gpui::test]
fn can_trigger_command_that_is_sharing_keybinding_with_chord(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("cmd+k cmd+x", "chordCommand", None), kb_item("cmd+k", "simpleCommand", Some("key1"))], cx);
    set_context(&workbench, "key1", Some(true), cx);
    assert_eq!(press(&workbench, "cmd-k", cx, &calls), (vec!["simpleCommand".into()], None, None));
    set_context(&workbench, "key1", None, cx);
    assert_eq!(press(&workbench, "cmd-k", cx, &calls), (vec![], Some(waiting()), None));
    assert_eq!(press(&workbench, "cmd-x", cx, &calls), (vec!["chordCommand".into()], None, None));
}

#[gpui::test]
fn cannot_trigger_chord_if_command_is_overwriting(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("cmd+k cmd+x", "chordCommand", Some("key1")), kb_item("cmd+k", "simpleCommand", None)], cx);
    assert_eq!(press(&workbench, "cmd-k", cx, &calls), (vec!["simpleCommand".into()], None, None));
    set_context(&workbench, "key1", Some(true), cx);
    assert_eq!(press(&workbench, "cmd-k", cx, &calls), (vec!["simpleCommand".into()], None, None));
    assert_eq!(press(&workbench, "cmd-x", cx, &calls), (vec![], None, None));
}

#[gpui::test]
fn can_have_spying_command(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("cmd+k", "^simpleCommand", None)], cx);
    assert_eq!(press(&workbench, "cmd-k", cx, &calls), (vec!["simpleCommand".into()], None, None));
}

/// contextkeys.ts `InputFocusedContext`: a focused code editor's text is an input, so `!inputFocus` keybindings stay
/// off there.
#[gpui::test]
fn a_focused_text_editor_is_an_input(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("a", "outside", Some("!inputFocus"))], cx);
    assert_eq!(press(&workbench, "a", cx, &calls).0, ["outside"]);
    let input = workbench.update_in(cx, |workbench, window, cx| {
        window.focus(&workbench.editor_focus, cx);
        workbench.key_context(window).get("inputFocus").cloned()
    });
    assert_eq!(input, Some(Value::Bool(true)));
}

/// editor.contribution.ts: an untitled editor shows in `TextResourceEditor`, so `activeEditor` holds its id and
/// markdown-language-features' Open as Preview, which asks for the text file editor, stays hidden.
#[gpui::test]
fn an_untitled_editor_is_a_text_resource_editor(cx: &mut TestAppContext) {
    let (workbench, cx, _) = workbench_with(Vec::new(), cx);
    let active_editor = workbench.update_in(cx, |workbench, window, cx| {
        drop(workbench.execute_command("workbench.action.files.newUntitledFile", Vec::new(), window, cx));
        workbench.key_context(window)["activeEditor"].clone()
    });
    assert_eq!(active_editor, "workbench.editors.textResourceEditor");
}

/// keybindingService.ts `UserKeybindings`: an edit of keybindings.json made outside the app reaches the file watcher
/// and applies 50 ms later.
#[gpui::test]
fn an_outside_edit_of_keybindings_json_applies(cx: &mut TestAppContext) {
    let items = || vec![kb_item("cmd+k", "first", None), kb_item("cmd+j", "second", None)];
    let (workbench, cx, calls) = workbench_with(items(), cx);
    let dir = std::env::temp_dir().join(format!("rscode-keybindings-watch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let user_file = dir.join("keybindings.json");
    std::fs::write(&user_file, "[]").unwrap();
    workbench.update(cx, |workbench, _| workbench.load_keybindings(items(), user_file.clone()));
    assert_eq!(press(&workbench, "cmd-k", cx, &calls).0, vec!["first".to_string()]);
    cx.executor().allow_parking();
    workbench.update(cx, |workbench, cx| workbench.start_keybindings_watcher(cx));
    // fileService.ts `onDidWatchError`: the keybindings watcher reports to the window's.
    workbench.read_with(cx, |workbench, _| assert!(std::sync::Arc::ptr_eq(&workbench.keybindings.watcher.as_ref().unwrap().error_handler().unwrap(), &workbench.watch_errors)));
    std::thread::sleep(std::time::Duration::from_millis(200));
    std::fs::write(&user_file, r#"[{ "key": "cmd+k", "command": "second" }]"#).unwrap();
    let mut ran = Vec::new();
    // 15 steps of 60 ms stay under the 1 s of a polling reload.
    for _ in 0..15 {
        std::thread::sleep(std::time::Duration::from_millis(200));
        cx.executor().advance_clock(std::time::Duration::from_millis(60));
        ran = press(&workbench, "cmd-k", cx, &calls).0;
        if ran == ["second"] {
            break;
        }
    }
    assert_eq!(ran, vec!["second".to_string()]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Presses and releases the modifier keys of `modifiers` with no other key, which GPUI reports as one keystroke on
/// the release, and returns the commands it ran. Upstream has no tests of `_singleModifierDispatch`; the cases below
/// follow its branches.
fn tap(modifiers: gpui::Modifiers, cx: &mut VisualTestContext, calls: &Calls) -> Vec<String> {
    cx.simulate_modifiers_change(modifiers);
    cx.simulate_modifiers_change(gpui::Modifiers::none());
    cx.run_until_parked();
    calls.borrow_mut().drain(..).map(|(id, _)| id).collect()
}

fn meta() -> gpui::Modifiers {
    gpui::Modifiers { platform: true, ..Default::default() }
}

/// Focuses an element, through which the window's key up and modifier events reach the workbench's listeners.
fn focus_an_element(workbench: &Entity<Workbench>, cx: &mut VisualTestContext) {
    workbench.update_in(cx, |workbench, window, cx| window.focus(&workbench.action_bar_focus("activity", "workbench.view.explorer", cx), cx));
    cx.run_until_parked();
}

/// Lets `key` go up in the window.
fn key_up(workbench: &Entity<Workbench>, key: &str, cx: &mut VisualTestContext) {
    focus_an_element(workbench, cx);
    cx.simulate_event(gpui::KeyUpEvent { keystroke: crate::parse_keystroke(key).unwrap() });
}

#[gpui::test]
fn a_single_modifier_chord_is_dispatched_on_the_second_press(cx: &mut TestAppContext) {
    let items = vec![kb_item("shift shift", "shiftCommand", None), kb_item("ctrl ctrl", "ctrlCommand", None), kb_item("alt alt", "altCommand", None), kb_item("meta meta", "metaCommand", None)];
    let (_workbench, cx, calls) = workbench_with(items, cx);
    for (modifiers, command) in [(gpui::Modifiers::shift(), "shiftCommand"), (gpui::Modifiers::control(), "ctrlCommand"), (gpui::Modifiers::alt(), "altCommand"), (meta(), "metaCommand")] {
        assert_eq!(tap(modifiers, cx, &calls), Vec::<String>::new(), "{command} waits for the second press");
        assert_eq!(tap(modifiers, cx, &calls), [command]);
    }
}

#[gpui::test]
fn a_single_modifier_is_cleared_after_300ms(cx: &mut TestAppContext) {
    let (_workbench, cx, calls) = workbench_with(vec![kb_item("shift shift", "shiftCommand", None)], cx);
    assert_eq!(tap(gpui::Modifiers::shift(), cx, &calls), Vec::<String>::new());
    cx.executor().advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    assert_eq!(tap(gpui::Modifiers::shift(), cx, &calls), Vec::<String>::new());
    cx.executor().advance_clock(std::time::Duration::from_millis(299));
    cx.run_until_parked();
    assert_eq!(tap(gpui::Modifiers::shift(), cx, &calls), ["shiftCommand"]);
}

#[gpui::test]
fn a_single_modifier_is_cleared_by_another_modifier_or_key_up(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("shift shift", "shiftCommand", None), kb_item("ctrl ctrl", "ctrlCommand", None)], cx);
    assert_eq!(tap(gpui::Modifiers::shift(), cx, &calls), Vec::<String>::new());
    assert_eq!(tap(gpui::Modifiers::control(), cx, &calls), Vec::<String>::new());
    assert_eq!(tap(gpui::Modifiers::control(), cx, &calls), Vec::<String>::new(), "the mismatch stored nothing");
    key_up(&workbench, "a", cx);
    assert_eq!(tap(gpui::Modifiers::control(), cx, &calls), Vec::<String>::new());
    assert_eq!(tap(gpui::Modifiers::control(), cx, &calls), ["ctrlCommand"]);
}

#[gpui::test]
fn a_modifier_pressed_together_with_another_key_is_not_a_press(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("shift shift", "shiftCommand", None)], cx);
    for _ in 0..2 {
        cx.simulate_modifiers_change(gpui::Modifiers::shift());
        cx.simulate_keystrokes("shift-a");
        key_up(&workbench, "shift-a", cx);
        cx.simulate_modifiers_change(gpui::Modifiers::none());
        cx.run_until_parked();
    }
    assert_eq!(calls.borrow_mut().drain(..).map(|(id, _)| id).collect::<Vec<_>>(), Vec::<String>::new(), "typing `A` twice is no `shift shift`");
    assert_eq!(tap(gpui::Modifiers::shift(), cx, &calls), Vec::<String>::new());
    assert_eq!(tap(gpui::Modifiers::shift(), cx, &calls), ["shiftCommand"], "the next two taps dispatch on the second");
}

/// The keystroke of a lone modifier is also its release, so a bound double tap still lets the elements see the
/// modifiers go up.
#[gpui::test]
fn a_single_modifier_chord_lets_the_modifier_release_through(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("meta meta", "metaCommand", None)], cx);
    focus_an_element(&workbench, cx);
    let link_modifier = |cx: &mut VisualTestContext| workbench.read_with(cx, |workbench, _| workbench.terminal_view.link_modifier);
    assert_eq!(tap(meta(), cx, &calls), Vec::<String>::new());
    assert!(!link_modifier(cx));
    cx.simulate_modifiers_change(meta());
    assert!(link_modifier(cx), "the terminal's link modifier is down");
    cx.simulate_modifiers_change(gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(calls.borrow_mut().drain(..).map(|(id, _)| id).collect::<Vec<_>>(), ["metaCommand"]);
    assert!(!link_modifier(cx), "the terminal saw the modifier go up");
}

#[gpui::test]
fn a_single_modifier_chord_is_not_dispatched_while_an_ime_composition_is_in_progress(cx: &mut TestAppContext) {
    let (workbench, cx, calls) = workbench_with(vec![kb_item("shift shift", "shiftCommand", None)], cx);
    workbench.update(cx, |workbench, _| workbench.marked_text = Some(0..1));
    assert_eq!(tap(gpui::Modifiers::shift(), cx, &calls), Vec::<String>::new());
    assert_eq!(tap(gpui::Modifiers::shift(), cx, &calls), Vec::<String>::new());
}
