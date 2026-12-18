//! Render declarative results in existing JDE views. A module cannot return an editor command,
//! HTML, a file to open, or code for the UI thread to evaluate.
use super::Workbench;
use crate::editor::PANEL_GROUP;
use crate::notifications::{Notification, Severity};
use crate::output::{OUTPUT_SCHEME, OutputChannel};
use ::jde_modules::Surface;
use gpui::{Context, Window};
use serde_json::Value;
use std::path::{Path, PathBuf};

impl Workbench {
    pub(super) fn show_module_result(
        &mut self,
        module: &str,
        command: &str,
        title: String,
        surface: Surface,
        result: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = match result {
            Value::String(s) => s,
            Value::Null => String::new(),
            other => other.to_string(),
        };
        // Long messages and strings resembling actionable notification links stay plain text.
        if surface == Surface::Message && text.len() <= 1024 && !text.contains("](") {
            let message = if text.is_empty() {
                title
            } else {
                format!("{title}\n{text}")
            };
            self.notify(Notification::new(Severity::Info, message));
            cx.notify();
            return;
        }
        let id = format!("jde-module:{module}:{command}");
        match self.output.channel_mut(&id) {
            Some(channel) if channel.snapshot.is_some() => {
                channel.snapshot = Some(text.into());
                channel.label = title;
                self.update_output_channel(&id, 2, Some(0), cx);
            }
            Some(_) => return,
            None => {
                let mut channel = OutputChannel::new(id.clone(), title, PathBuf::new(), false);
                channel.snapshot = Some(text.into());
                self.output.register_channel(channel);
                self.output_channels_changed(window, cx);
            }
        }
        if surface == Surface::Panel {
            self.show_output_channel(&id, false, window, cx);
        } else {
            self.open_output_resource(&id, window, cx);
        }
    }

    pub(super) fn close_module_results(
        &mut self,
        module: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prefix = format!("jde-module:{module}:");
        let ids: Vec<_> = self
            .output
            .channels
            .iter()
            .filter(|channel| channel.snapshot.is_some() && channel.id.starts_with(&prefix))
            .map(|channel| channel.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        for id in &ids {
            // Clear even an inactive shared model before dropping the profile.
            self.update_output_channel(id, 3, None, cx);
            self.output.remove_channel(id);
        }
        self.output_channels_changed(window, cx);
        let mut groups = self.editors.group_ids_mru();
        if self.output_editor().is_some() && !groups.contains(&PANEL_GROUP) {
            groups.push(PANEL_GROUP)
        }
        for group in groups {
            self.with_group(group, |w| {
                for index in (0..w.editors.editors.len()).rev() {
                    let editor = &w.editors.editors[index];
                    if ids
                        .iter()
                        .any(|id| editor.document().is(OUTPUT_SCHEME, Path::new(id)))
                    {
                        w.editors.close(index);
                    }
                }
            });
        }
        self.editors_changed(cx);
    }
}
