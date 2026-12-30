//! The host owns the review. An interactive page cannot request a workspace
//! import, supply paths, or acknowledge the previous publisher on the user's behalf.
use super::{Manager, Workbench, manager, review, tr};
use crate::notifications::{Notification, Severity};
use crate::workbench::dialog_view::DialogButton;
use gpui::{AsyncWindowContext, WeakEntity};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) async fn before_launch(
    w: &WeakEntity<Workbench>,
    cx: &mut AsyncWindowContext,
    manager: &Manager,
    module: String,
    project: PathBuf,
    cancel: &Arc<AtomicBool>,
) -> bool {
    let current = |w: &Workbench| {
        !cancel.load(Ordering::Acquire)
            && w.workspace_trust.is_trusted()
            && w.cassini_project() == Some(project.as_path())
            && w.modules
                .running
                .as_ref()
                .is_some_and(|job| Arc::ptr_eq(&job.cancel, cancel))
    };
    let (reader, id, path) = (manager.clone(), module.clone(), project.clone());
    let result = cx
        .background_executor()
        .spawn(async move { reader.workspace_recovery(&id, &path, true) })
        .await;
    if !w.update(cx, |w, _| current(w)).unwrap_or(false) {
        return false;
    }
    let recovery = match result {
        Ok(None) => return true,
        Ok(Some(data)) => data,
        Err(_) => {
            let _ = w.update(cx, |w, cx| {
                w.notify_error(tr(
                    "Could not check previous workspace data. No files were replaced.",
                    "Не удалось проверить предыдущие данные проекта. Файлы не изменены.",
                ));
                cx.notify();
            });
            return false;
        }
    };
    let name = manager::builtin_name(&module).unwrap_or("JDE");
    let Some(candidate) = recovery.same_project else {
        // Do not guess which other project the user meant. The CLI exports
        // a separate snapshot and requires review before importing into an empty slot.
        let _ = w.update(cx, |w, cx| {
            let help = tr("Other workspace data exists. To recover a moved project, close the tab and review local copies with jde-module workspace-list.", "Есть данные другого проекта или издателя. Если папка переехала, закройте вкладку и проверьте копии через jde-module workspace-list.");
            w.notify(Notification::new(Severity::Info, format!("{name} · {help}")));
            cx.notify();
        });
        return true;
    };
    let (old, new, revision) = (
        &candidate.publisher,
        &recovery.publisher,
        candidate.revision,
    );
    let mut prompt = review::dialog(
        format!(
            "{name} · {}",
            tr("Restore Project Data?", "Восстановить данные проекта?")
        ),
        if crate::nls::is_russian() {
            format!(
                "Издатель изменился. Передать новому издателю копию данных этого проекта (редакция {revision})? Исходная копия сохранится.\n\nПрежний ключ\n{old}\n\nНовый ключ\n{new}"
            )
        } else {
            format!(
                "The publisher changed. Give the new publisher a copy of this project's data (revision {revision})? The original will be kept.\n\nPrevious key\n{old}\n\nNew key\n{new}"
            )
        },
        tr("Restore a Copy", "Восстановить копию"),
    );
    prompt.buttons.push(DialogButton {
        label: tr("Start Empty", "Начать с нуля").into(),
        detail: None,
    });
    let Ok(reply) = w.update(cx, |w, cx| {
        let reply = w.show_custom_dialog(prompt, cx);
        w.guard_destructive_choice(0);
        reply
    }) else {
        return false;
    };
    let Ok(answer) = reply.await else {
        return false;
    };
    if !w.update(cx, |w, _| current(w)).unwrap_or(false) {
        return false;
    }
    match answer.button {
        2 => return true,
        0 => {}
        _ => return false,
    }
    let (writer, path, stop) = (manager.clone(), project.clone(), cancel.clone());
    let result = cx
        .background_executor()
        .spawn(async move {
            if stop.load(Ordering::Acquire) {
                return Err("cancelled".to_owned());
            }
            writer.restore_workspace(&module, &path, true, &candidate)
        })
        .await;
    w.update(cx, |w, cx| {
        if !current(w) { return false; }
        let ok = result.is_ok();
        match result {
            Ok(restored) => {
                let (rev, available, missing) = (restored.revision, restored.restored_links, restored.unavailable_links);
                let text = if crate::nls::is_russian() {
                    format!("{name} · Восстановлена редакция {rev}. Ссылок на включённые модули — {available}, на недоступные — {missing}.")
                } else {
                    format!("{name} · Restored revision {rev}. Links to enabled modules — {available}, unavailable — {missing}.")
                };
                w.notify(Notification::new(Severity::Info, text));
            }
            Err(_) => w.notify_error(tr("Could not restore the reviewed copy. Check the project and publisher, then reopen the module.", "Не удалось восстановить выбранную копию. Проверьте проект и издателя и откройте модуль заново.")),
        };
        cx.notify();
        ok
    }).unwrap_or(false)
}
