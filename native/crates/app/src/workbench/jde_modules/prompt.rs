//! Interactive module requests carry no executable links or default answers.
//! A prompt may only dismiss its own widget, including on timeout or revocation.
use super::{Event, Workbench, review, tr};
use crate::quick_input::{Entry, Item, Kind, QuickInput};
use gpui::{Context, FocusHandle, Window};
use std::sync::atomic::Ordering;

pub(super) enum Pending {
    Text(FocusHandle),
    Choice(i64),
}

impl Workbench {
    pub(in crate::workbench) fn dismiss_module_prompt(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cancelled: Vec<_> = self
            .modules
            .sessions
            .iter()
            .filter(|session| {
                session.running.cancel.load(Ordering::Acquire) && session.running.prompt.is_some()
            })
            .map(|session| session.running.cancel.clone())
            .collect();
        for cancel in cancelled {
            self.with_module_session(&cancel, |w| w.dismiss_current_module_prompt(window, cx));
        }
        self.dismiss_current_module_prompt(window, cx);
    }

    fn dismiss_current_module_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self
            .modules
            .running
            .as_mut()
            .and_then(|job| job.prompt.take())
        {
            Some(Pending::Choice(id)) => self.hide_quick_input_by_id(id, window, cx),
            Some(Pending::Text(focus)) => {
                if let Some(shown) = self.dialogs.first()
                    && shown
                        .inputs
                        .first()
                        .is_some_and(|field| field.focus == focus)
                    && let Some(cancel) = shown.dialog.cancel
                {
                    self.close_custom_dialog(cancel, cx);
                }
            }
            None => {}
        }
    }

    pub(super) fn module_prompt(
        &mut self,
        event: Event,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Event::Prompt {
            module,
            label,
            items,
            reply,
        } = event
        else {
            return;
        };
        let Some(job) = &self.modules.running else {
            return;
        };
        if !job.invocation
            || job.cancel.load(Ordering::Acquire)
            || job.prompt.is_some()
            || !self.dialogs.is_empty()
            || self.quick_inputs.current().is_some()
        {
            let _ = reply.try_send(None);
            return;
        }
        let cancel = job.cancel.clone();
        let title = format!("{} · {module}", tr("JDE Module", "Модуль JDE"));
        let (pending, answer): (
            Pending,
            futures::future::LocalBoxFuture<'static, Option<String>>,
        ) = if items.is_empty() {
            let mut dialog = review::dialog(
                title,
                format!(
                    "{label}\n\n{}",
                    tr(
                        "This answer goes to the module. Do not enter credentials.",
                        "Ответ получит модуль. Не вводите пароли и токены."
                    )
                ),
                tr("Send", "Отправить"),
            );
            dialog.icon = "package";
            dialog
                .inputs
                .push(review::input(tr("Your answer", "Ваш ответ"), ""));
            let result = self.show_input_dialog(dialog, window, cx);
            let focus = self.dialogs[0].inputs[0].focus.clone();
            (
                Pending::Text(focus),
                Box::pin(async move {
                    let response = result.await.ok()?;
                    if response.button != 0 {
                        return None;
                    }
                    response.values.into_iter().next()
                }),
            )
        } else {
            let mut picker = QuickInput::new(0, Kind::QuickPick);
            picker.title = Some(title);
            picker.placeholder = Some(label);
            picker.sort_by_label = false;
            picker.set_items(
                items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        Entry::Item(Item {
                            handle: index as i64,
                            label: item.clone(),
                            ..Default::default()
                        })
                    })
                    .collect(),
            );
            let result = self.choose(picker, window, cx);
            let Some(current) = self.quick_inputs.current() else {
                return;
            };
            (
                Pending::Choice(current.id),
                Box::pin(async move {
                    let index = result.await.ok()?.ok()?.as_u64()?;
                    items.into_iter().nth(index as usize)
                }),
            )
        };
        let Some(job) = &mut self.modules.running else {
            return;
        };
        job.prompt = Some(pending);
        cx.spawn_in(window, async move |workbench, cx| {
            let value = answer.await;
            let _ = workbench.update_in(cx, |w, _, _| {
                w.with_module_session(&cancel, |w| {
                    if let Some(job) = &mut w.modules.running
                        && job.prompt.take().is_some()
                        && !cancel.load(Ordering::Acquire)
                    {
                        let _ = reply.try_send(value);
                    }
                });
            });
        })
        .detach();
    }
}
