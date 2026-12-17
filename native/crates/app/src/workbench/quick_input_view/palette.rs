//! Native version of the JDE title-bar palette. The same QuickInput and list stay alive
//! while an outer clip reveals their contents, including on an interrupted close.
use super::*;
use gpui::{AnyView, Entity, Render, StyleRefinement, WeakEntity};

pub(super) struct Palette {
    owner: WeakEntity<Workbench>,
    _subscription: Subscription,
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.owner.update(cx, |w, cx| w.draw_palette(window, cx)).unwrap_or_else(|_| div())
    }
}

impl Workbench {
    pub(super) fn palette_widget(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let owner = cx.entity();
        let view: &mut Entity<Palette> = self
            .quick_inputs
            .palette_view
            .get_or_insert_with(|| cx.new(|cx| Palette { owner: owner.downgrade(), _subscription: cx.observe(&owner, |_, _, cx| cx.notify()) }));
        let viewport = window.viewport_size();
        AnyView::from(view.clone()).cached(StyleRefinement::default().absolute().top_0().left_0().w(viewport.width).h(viewport.height)).into_any_element()
    }

    fn draw_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (input, interactive) = match (self.quick_inputs.current(), self.quick_inputs.closing.as_ref()) {
            (Some(current), _) => (current.clone(), true),
            (None, Some((closing, _))) => (closing.clone(), false),
            (None, None) => return div(),
        };
        let now = cx.background_executor().now();
        let reduced = self.is_motion_reduced();
        if reduced && !interactive {
            return div();
        }
        let curtain = self.quick_inputs.curtain;
        let reveal = if reduced || self.quick_inputs.drag.is_some() { 1. } else { curtain.at(now) };
        if !reduced && !curtain.remaining(now).is_zero() {
            window.request_animation_frame();
        }
        let viewport = window.viewport_size();
        let width = widget_width(f32::from(viewport.width));
        let (top, left) = self.quick_inputs.view_state.unwrap_or_default();
        let top = top.map_or(TOP, |y| (f32::from(viewport.height) * y).round());
        let left = (f32::from(viewport.width) * left.unwrap_or(0.5) - width / 2.).round();
        let trim = (0.5 * (width - 350.).max(0.) * (1. - reveal)).round();
        let commands = input.input_box.value.starts_with('>');
        let ru = crate::nls::is_russian();
        let context = self.key_context(window);
        let caps = |cmd: &str| {
            let item = self.keybindings.resolver.lookup_primary_keybinding(cmd, &context)?;
            let chords: Vec<_> = item.keybinding.iter().map(|chord| chord.key_caps()).collect();
            Some(self.keybinding_label(&chords, false, false))
        };
        let back = caps("quickInput.previous");
        let next = caps("quickInput.next");
        let accept = caps("quickInput.accept");
        let hide = caps("quickInput.hide");
        let navigation = back.is_some() || next.is_some();
        let has_accept = accept.is_some();
        let footer = div()
            .flex_none()
            .h(px(38.))
            .px(px(14.))
            .flex()
            .items_center()
            .overflow_hidden()
            .whitespace_nowrap()
            .bg(self.color("editorWidget.background"))
            .text_color(self.color("descriptionForeground"))
            .text_size(px(12.))
            .children(back)
            .children(next)
            .when(navigation, |bar| bar.child(div().ml(px(5.)).mr(px(14.)).child(if ru { "Выбрать" } else { "Select" })))
            .children(accept)
            .when(has_accept, |bar| {
                bar.child(div().ml(px(5.)).child(match (commands, ru) {
                    (true, true) => "Выполнить",
                    (true, false) => "Run",
                    (_, true) => "Открыть",
                    _ => "Open",
                }))
            })
            .child(div().flex_1())
            .child(input.order.len().to_string());
        let field = self.quick_input_header(&input, interactive, window, cx).px(px(6. + trim));
        let mut header = div().relative().flex_none().child(field);
        if interactive {
            let prefix = crate::workbench::quick_access::picker_prefix(&input.input_box.value);
            let clear = (input.input_box.value != prefix).then(|| {
                self.icon("close", 19., 13., self.foreground_or("quickInput.foreground"))
                    .id("quick-input-clear")
                    .rounded_full()
                    .bg(self.color("toolbar.hoverBackground"))
                    .cursor_pointer()
                    .hover(|button| button.bg(self.color("toolbar.activeBackground")))
                    .on_click(cx.listener(move |w, _: &ClickEvent, window, cx| {
                        w.with_current_quick_input(window, cx, |input| input.set_value(prefix.to_owned()));
                        window.focus(&w.quick_inputs.focus, cx);
                        cx.notify();
                    }))
            });
            let close = div()
                .id("jde-palette-close")
                .debug_selector(|| "jde-palette-close".into())
                .aria_label(crate::nls::tr("Close").to_string())
                .track_focus(&self.quick_inputs.palette_close)
                .rounded(px(6.))
                .border_1()
                .border_color(if self.quick_inputs.palette_close.is_focused(window) { self.color("focusBorder") } else { rgba(0) })
                .cursor_pointer()
                .hover(|button| button.bg(self.color("toolbar.hoverBackground")))
                .child(hide.unwrap_or_else(|| self.icon("close", 19., 13., self.foreground_or("quickInput.foreground"))))
                .on_click(cx.listener(|w, _: &ClickEvent, window, cx| {
                    drop(w.execute_command("quickInput.hide", Vec::new(), window, cx));
                }))
                .on_key_down(cx.listener(|w, event: &gpui::KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    if key.modifiers.control || key.modifiers.alt || key.modifiers.platform {
                        return;
                    }
                    match key.key.as_str() {
                        "tab" => {
                            window.focus(&w.quick_inputs.focus, cx);
                            cx.notify();
                        }
                        "enter" | "space" | "escape" => drop(w.execute_command("quickInput.hide", Vec::new(), window, cx)),
                        _ => return,
                    }
                    cx.stop_propagation();
                }));
            header = header.child(div().absolute().right(px(18. + trim)).top(px(16.)).flex().items_center().gap(px(5.)).children(clear).child(close));
        }
        let story = self.quick_inputs.story.as_ref();
        let no_results = story.is_some_and(|s| s.cue == motion::Cue::Empty);
        let art = story.and_then(|story| story.draw(reduced, cx));
        let busy = story.is_some_and(|s| s.cue != motion::Cue::Empty);
        let limit = self.quick_input_list_max_height(window).min(20. * ROW_HEIGHT);
        let mut body = div().flex_none().flex().flex_col().pt(px(6.)).overflow_hidden().children(input.message().map(|msg| self.quick_input_message(&input, msg)));
        if no_results || (busy && art.is_some() && input.order.is_empty()) {
            let label = match (no_results, ru) {
                (true, true) => "Ничего не нашёл",
                (true, _) => "No matches found",
                (_, true) => "Ищу…",
                _ => "Searching…",
            };
            let hint = match (commands, ru) {
                (true, true) => "Попробуйте ввести часть названия команды",
                (true, false) => "Try part of the command name",
                (_, true) => "Попробуйте изменить запрос",
                (_, false) => "Try a different query",
            };
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .py(px(20.))
                    .gap(px(8.))
                    .children(art)
                    .child(div().text_size(px(19.)).line_height(px(26.)).font_weight(FontWeight::SEMIBOLD).child(label))
                    .when(no_results, |empty| empty.child(div().text_color(self.color("descriptionForeground")).child(hint))),
            );
        } else {
            body = body
                .child(self.quick_input_progress(&input))
                .child(self.quick_input_list(&input, interactive, window, cx))
                .when(!input.order.is_empty(), |list| list.child(footer));
        }
        let shadow = BoxShadow { color: rgba(0x00000042).into(), offset: point(px(0.), px(8.)), blur_radius: px(18.), spread_radius: px(0.), inset: false };
        let panel = div()
            .relative()
            .overflow_hidden()
            .rounded(px(18.))
            .bg(self.color("quickInput.background"))
            .shadow(vec![shadow])
            .when_some(self.theme.color("contrastBorder"), |d, border| d.border_1().border_color(border))
            .when(reveal < 1., |d| d.max_h(px((limit + 72.) * reveal)).opacity(reveal))
            .child(body);
        let widget = div()
            .id("quick-input-widget")
            .absolute()
            .top(px(top))
            .left(px(left))
            .w(px(width))
            .flex()
            .flex_col()
            .when(interactive, |widget| {
                widget.occlude().child(self.quick_input_drag_tracker(cx)).on_mouse_down_out(cx.listener(|w, _, window, cx| w.quick_input_focus_lost(window, cx)))
            })
            .text_color(self.foreground_or("quickInput.foreground"))
            .child(header)
            .child(panel);
        div().size_full().child(widget)
    }
}
