//! messageController.ts `MessageController`: a message above the cursor (the `messageoverlay` content widget, which
//! may overflow the editor), closed by a cursor move, the editor text losing the focus, another model, the mouse
//! leaving the lines around it, or Escape (`leaveEditorMessage`).

use std::ops::Range;
use std::time::Duration;

use gpui::{Animation, AnimationExt, Bounds, Context, Div, InteractiveElement, InteractiveText, IntoElement, ParentElement, PathBuilder, Size, Stateful, StatefulInteractiveElement, Styled, StyledText, Task, TextRun, Window, canvas, deferred, div, point, prelude::FluentBuilder, px};
use serde_json::Value;

use super::Workbench;
use super::peek_view::UI_FONT;
use crate::editor::{OpenEditor, Position, VerticalReveal};

pub struct MessagePart {
    text: String,
    command: Option<(&'static str, Vec<Value>)>,
}

impl MessagePart {
    pub fn text(text: impl Into<String>) -> Self {
        MessagePart { text: text.into(), command: None }
    }

    /// A `command:` link of trusted markdown: a click closes the message and runs the command.
    pub fn link(text: &'static str, command: &'static str, args: Vec<Value>) -> Self {
        MessagePart { text: text.into(), command: Some((command, args)) }
    }
}

/// The message's markdown source, as `alert(message.value)` reads it: links as `[text](command:id?args)`.
fn markdown_value(parts: &[MessagePart]) -> String {
    let mut value = String::new();
    for part in parts {
        match &part.command {
            None => value.push_str(&part.text),
            Some((command, args)) if args.is_empty() => value.push_str(&format!("[{}](command:{command})", part.text)),
            Some((command, args)) => value.push_str(&format!("[{}](command:{command}?{})", part.text, super::content_hover::encode_uri_component(&Value::from(args.clone()).to_string()))),
        }
    }
    value
}

#[derive(Default)]
pub(super) struct EditorMessages {
    current: Option<EditorMessage>,
    /// `MessageWidget.fadeOut`: the closed message fades for 100ms before it goes.
    closing: Option<(EditorMessage, Task<()>)>,
    shown: usize,
}

struct EditorMessage {
    parts: Vec<MessagePart>,
    model_id: u32,
    position: Position,
    /// The cursor positions at show; a change closes the message (`onDidChangeCursorPosition`).
    cursors: Vec<Position>,
    /// The model lines from 3 above the message's to 3 below the first line the mouse moved over.
    mouse_bounds: Option<Range<usize>>,
    mouse_over: bool,
    serial: usize,
}

/// messageController.css: 8px for the anchor arrow beside a 1px bordered box with 2px by 4px padding.
const ANCHOR_HEIGHT: f32 = 8.;
const MESSAGE_LINE_HEIGHT: f32 = 18.;

/// Keep the content widget within the window, including a long translated
/// explanation with inline commands and the high-contrast frame.
fn message_size(text: &str, window: &Window, max_width: f32, max_height: f32, border: f32) -> Size<f32> {
    let (font, size) = super::floating::label_font(window, 13.);
    let run = TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    let inset = 2. * (4. + border);
    let available = (max_width - inset).max(1.);
    let text = gpui::SharedString::from(text.to_owned());
    let multiline = text.contains('\n');
    let width = if multiline { available } else {
        f32::from(window.text_system().shape_line(text.clone(), size, std::slice::from_ref(&run), None).width).ceil()
    };
    let lines = if width > available || multiline {
        window.text_system().shape_text(text, size, &[run], Some(px(available)), None)
            .map(|lines| lines.iter().map(|line| line.wrap_boundaries().len() + 1).sum::<usize>()).unwrap_or(1).max(1)
    } else {
        1
    };
    let height = lines as f32 * MESSAGE_LINE_HEIGHT + 2. * (2. + border) + ANCHOR_HEIGHT;
    Size { width: width.max(16.).min(available) + inset, height: height.min(max_height) }
}

impl Workbench {
    /// `showMessage` at the primary cursor, revealing its line in the center when it is outside the viewport.
    pub(super) fn show_editor_message(&mut self, parts: Vec<MessagePart>, cx: &mut Context<Self>) {
        self.aria_alert(&markdown_value(&parts));
        let viewport = self.editors.viewport;
        let Some(editor) = self.editors.active_mut() else { return };
        let position = editor.selection().head;
        let cursors = editor.selections.iter().map(|selection| selection.head).collect();
        let scroll = editor.scroll;
        editor.reveal_range(position, position, VerticalReveal::CenterIfOutsideViewport, viewport);
        let (model_id, scrolled) = (editor.model_id, editor.scroll != scroll);
        self.editor_message.shown += 1;
        self.editor_message.closing = None;
        self.editor_message.current = Some(EditorMessage { parts, model_id, position, cursors, mouse_bounds: None, mouse_over: false, serial: self.editor_message.shown });
        if scrolled {
            self.editor_scrolled(cx);
        }
        cx.notify();
    }

    /// `messageVisible`.
    pub(super) fn editor_message_visible(&self) -> bool {
        self.editor_message.current.is_some()
    }

    /// `closeMessage`.
    pub(super) fn close_editor_message(&mut self, cx: &mut Context<Self>) {
        let Some(message) = self.editor_message.current.take() else { return };
        if self.is_motion_reduced() {
            self.editor_message.closing = None;
            cx.notify();
            return;
        }
        let fade = cx.spawn(async move |workbench, cx| {
            cx.background_executor().timer(Duration::from_millis(100)).await;
            let _ = workbench.update(cx, |workbench, cx| {
                workbench.editor_message.closing = None;
                cx.notify();
            });
        });
        self.editor_message.closing = Some((message, fade));
        cx.notify();
    }

    /// Closes the message once a cursor moved or the active editor shows another model.
    pub(super) fn close_editor_message_on_cursor_change(&mut self, cx: &mut Context<Self>) {
        let Some(message) = &self.editor_message.current else { return };
        let moved = self.editors.active().is_none_or(|editor| editor.model_id != message.model_id || !editor.selections.iter().map(|selection| selection.head).eq(message.cursors.iter().copied()));
        if moved {
            self.close_editor_message(cx);
        }
    }

    /// `onDidBlurEditorText`, unless the mouse is over the message.
    pub(super) fn editor_message_text_blurred(&mut self, cx: &mut Context<Self>) {
        if self.editor_message.current.as_ref().is_some_and(|message| !message.mouse_over) {
            self.close_editor_message(cx);
        }
    }

    /// `onMouseMove` over a model line: the first move sets the bounds, a move outside them closes the message.
    pub(super) fn editor_message_mouse_moved(&mut self, line: usize, cx: &mut Context<Self>) {
        let Some(message) = self.editor_message.current.as_mut() else { return };
        match &message.mouse_bounds {
            None => message.mouse_bounds = Some(message.position.line.saturating_sub(3)..line + 3),
            Some(bounds) if !bounds.contains(&line) => self.close_editor_message(cx),
            Some(_) => {}
        }
    }

    pub(super) fn register_editor_message_commands(&mut self) {
        self.commands.register("leaveEditorMessage", |workbench, _, _, cx| {
            workbench.close_editor_message(cx);
            crate::commands::Outcome::done()
        });
    }

    /// The message widget of the text area: above the cursor, or below it when the window has no room above.
    pub(super) fn editor_message_widget(&self, editor: &OpenEditor, content_left: f32, char_width: f32, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (message, closing) = match (&self.editor_message.current, &self.editor_message.closing) {
            (Some(message), _) => (message, false),
            (None, Some((message, _))) => (message, true),
            (None, None) => return None,
        };
        if message.model_id != editor.model_id || editor.folding.is_hidden(message.position.line) {
            return None;
        }
        let view_line = editor.position_view_line(message.position, false);
        let anchor_left = editor.segment_pixel_left(editor.segment(view_line), message.position.column, char_width);
        let anchor_top = editor.line_top(view_line, self.editors.viewport) - editor.scroll.top;
        let text: String = message.parts.iter().map(|part| part.text.as_str()).collect();
        let viewport = window.viewport_size().map(f32::from);
        let bounds = self.text_area_bounds.get();
        let line = self.editors.viewport.line_height;
        let y = bounds.origin.y + anchor_top;
        let available = (y.max(viewport.height - y - line) - 22.).max(ANCHOR_HEIGHT + MESSAGE_LINE_HEIGHT + 8.);
        let border = if self.theme.kind.is_high_contrast() { 2. } else { 1. };
        let size = message_size(&text, window, viewport.width - 30., available, border);
        // Keep the tip on the cursor even when the box slides left to clear the window edge.
        let anchor = anchor_left - editor.scroll.left + content_left;
        let layout = layout_in_page(anchor - 6., anchor_top, line, size, bounds, viewport);
        let arrow_left = (anchor - layout.left - 4.).clamp(0., (size.width - 16.).max(0.));
        let widget = self.message_box(message, layout.below, size, arrow_left, cx);
        let widget = div().absolute().left(px(layout.left)).top(px(layout.top)).child(widget);
        let widget = match closing {
            _ if self.is_motion_reduced() => widget.into_any_element(),
            false => widget.with_animation(("editor-message-in", message.serial), Animation::new(Duration::from_millis(150)).with_easing(ease_out), |widget, delta| widget.opacity(delta)).into_any_element(),
            true => widget.with_animation(("editor-message-out", message.serial), Animation::new(Duration::from_millis(100)).with_easing(ease_out), |widget, delta| widget.opacity(1. - delta)).into_any_element(),
        };
        Some(deferred(widget).with_priority(1))
    }

    fn message_box(&self, message: &EditorMessage, below: bool, size: Size<f32>, arrow_left: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let high_contrast = self.theme.kind.is_high_contrast();
        let border = if cfg!(feature = "jde-ui") && !high_contrast {
            self.color("focusBorder").opacity(0.55)
        } else {
            self.color("inputValidation.infoBorder")
        };
        let link = self.hover_link_color("textLink.foreground");
        let mut text = String::new();
        let mut links = Vec::new();
        let mut commands = Vec::new();
        for part in &message.parts {
            if let Some(command) = &part.command {
                links.push(text.len()..text.len() + part.text.len());
                commands.push(command.clone());
            }
            text.push_str(&part.text);
        }
        let highlights = links.iter().map(|range| (range.clone(), gpui::HighlightStyle { color: Some(link.into()), ..Default::default() })).collect::<Vec<_>>();
        let weak = cx.entity().downgrade();
        let text = InteractiveText::new(("editor-message-links", message.serial), StyledText::new(text).with_highlights(highlights)).on_click(links, move |index, window, cx| {
            let (command, args) = &commands[index];
            let _ = weak.update(cx, |workbench, cx| {
                workbench.close_editor_message(cx);
                workbench.execute_command(command, args.clone(), window, cx);
            });
        });
        let boxed = div()
            .id("editor-message-body")
            .debug_selector(|| "editor-message-body".into())
            .w(px(size.width))
            .max_h(px(size.height - ANCHOR_HEIGHT))
            .overflow_y_scroll()
            .whitespace_normal()
            .px(px(4.))
            .py(px(2.))
            .font_family(UI_FONT)
            .line_height(px(MESSAGE_LINE_HEIGHT))
            .text_size(px(13.))
            .rounded(px(if cfg!(feature = "jde-ui") { 8. } else { 3. }))
            .bg(self.color("editorHoverWidget.background"))
            .when(!high_contrast, |message| super::floating::surface(message, self, 8.))
            .text_color(self.foreground_or("editorHoverWidget.foreground"))
            .border_color(border)
            .border(px(if high_contrast { 2. } else { 1. }))
            .child(text);
        let arrow = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                // The 8px CSS border triangle of `.anchor`: pointing down under the box, up over it when below.
                let (x, y) = (bounds.origin.x, bounds.origin.y);
                let (tip, base) = if below { (y, y + px(ANCHOR_HEIGHT)) } else { (y + px(ANCHOR_HEIGHT), y) };
                let mut path = PathBuilder::fill();
                path.move_to(point(x, base));
                path.line_to(point(x + px(16.), base));
                path.line_to(point(x + px(8.), tip));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, border);
                }
            },
        )
        .ml(px(arrow_left))
        .w(px(16.))
        .h(px(ANCHOR_HEIGHT));
        let widget = div().id("messageoverlay").flex().flex_col().on_hover(cx.listener(|workbench, hovered: &bool, _, _| {
            if let Some(message) = workbench.editor_message.current.as_mut() {
                message.mouse_over = *hovered;
            }
        }));
        match below {
            true => widget.child(arrow).child(boxed),
            false => widget.child(boxed).child(arrow),
        }
    }
}

fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(2)
}

#[cfg(test)]
#[gpui::test]
fn long_editor_messages_stay_inside_the_viewport(cx: &mut gpui::TestAppContext) {
    let (workbench, cx, _host, dir) = super::goto_symbol::tests::open(cx, "wrapped-message", "one\n");
    let text = "Проверьте разрешения на изменение файла и настройки текущего проекта. ".repeat(24);
    workbench.update_in(cx, |workbench, window, cx| {
        // The symbol fixture opens a file without loading the editor's keymap.
        workbench.load_keybindings(crate::keybindings::default_keybindings(&[]), dir.join("User/keybindings.json"));
        window.focus(&workbench.editor_focus, cx);
        let short = message_size("Короткое сообщение", window, 290., 100., 1.);
        let wrapped = message_size(&text, window, 290., 100., 1.);
        assert!(short.height < wrapped.height);
        assert_eq!(wrapped, gpui::size(290., 100.));
        workbench.show_editor_message(vec![MessagePart::text(text), MessagePart::link("Закрыть", "leaveEditorMessage", vec![])], cx);
    });
    cx.run_until_parked();
    let body = cx.debug_bounds("editor-message-body").unwrap();
    let viewport = cx.update(|window, _| window.viewport_size());
    assert!(body.left() >= px(0.) && body.right() <= viewport.width);
    assert!(body.top() >= px(0.) && body.bottom() <= viewport.height);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!workbench.read_with(cx, |workbench, _| workbench.editor_message_visible()));
}

#[derive(Debug, PartialEq)]
pub(super) struct MessageLayout {
    pub left: f32,
    pub top: f32,
    pub below: bool,
}

/// contentWidgets.ts `_layoutBoxInPage` and `_layoutHorizontalSegmentInPage` for the message, preferring ABOVE
/// then BELOW: the widget shifts to stay 15px inside the window and within its own width of the editor, and goes
/// below the line when its top would be less than 22px from the window's top. `left` is from the editor's left,
/// `anchor_top` the line's top in the editor and `line_height` its height, `editor` the editor's window bounds.
pub(super) fn layout_in_page(left: f32, anchor_top: f32, line_height: f32, size: Size<f32>, editor: Bounds<f32>, window: Size<f32>) -> MessageLayout {
    let Size { width, height } = size;
    let left = horizontal_in_page(left, width, editor, window);
    let above_top = anchor_top - height;
    let fits_above = editor.origin.y + above_top >= 22.;
    let below_top = anchor_top + line_height;
    let fits_below = editor.origin.y + below_top + height <= window.height - 22.;
    match fits_above || !fits_below {
        true => MessageLayout { left, top: above_top, below: false },
        false => MessageLayout { left, top: below_top, below: true },
    }
}

/// contentWidgets.ts `_layoutHorizontalSegmentInPage`: `left` from the editor's left, shifted to keep the widget
/// 15px inside the window and within its own width of the editor.
pub(super) fn horizontal_in_page(left: f32, width: f32, editor: Bounds<f32>, window: Size<f32>) -> f32 {
    let min_limit = 15f32.max(editor.origin.x - width);
    let max_limit = (editor.origin.x + editor.size.width + width).min(window.width - 15.);
    let mut absolute_left = editor.origin.x + left;
    let mut left = left;
    if absolute_left + width > max_limit {
        let delta = absolute_left - (max_limit - width);
        absolute_left -= delta;
        left -= delta;
    }
    if absolute_left < min_limit {
        left -= absolute_left - min_limit;
    }
    left
}
