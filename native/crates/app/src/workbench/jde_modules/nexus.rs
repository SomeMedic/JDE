//! The workbench owns the sidebar and its sash. Hubble and Pioneer supply
//! display rows, never commands, HTML, paths to icons or executable callbacks.
use super::{
    Workbench,
    manager::{NEXUS, PIONEER},
    rail, tr,
};
use crate::workbench::{
    hover::{HoverContent, HoverOptions},
    search_view::SideBarView,
};
use gpui::{
    AnyElement, Context, Div, FontWeight, Image, ImageFormat, Role, ScrollStrategy, SharedString,
    Stateful, UniformListScrollHandle, Window, accesskit::Action, div, img, prelude::*, px,
    uniform_list,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Mongo,
    Redis,
    Database,
    Collections,
    Views,
    Collection,
    View,
    Saved,
    Bookmark,
    More,
    Previous,
    Create,
    Group,
    Server,
    Ubuntu,
    Linux,
    Docker,
    Mac,
}

impl Kind {
    fn is_server(self) -> bool {
        matches!(
            self,
            Self::Server | Self::Ubuntu | Self::Linux | Self::Docker | Self::Mac
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    kind: Kind,
    label: String,
    level: u8,
    expanded: Option<bool>,
    count: Option<u32>,
    #[serde(default)]
    selected: bool,
    #[serde(default)]
    live: bool,
    #[serde(default)]
    locked: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    revision: u64,
    rows: Vec<Row>,
    engine: Option<Kind>,
    live_host: Option<String>,
    #[serde(default)]
    version: String,
    #[serde(default)]
    read_only: bool,
}

impl Snapshot {
    fn parse(value: Value, pioneer: bool) -> Option<Self> {
        // 32 connections + four branches of 120 entries and their paging controls.
        if value["rows"].as_array()?.len() > 544 {
            return None;
        }
        let mut data: Self = serde_json::from_value(value).ok()?;
        if data.revision == 0
            || !matches!(data.engine, None | Some(Kind::Mongo | Kind::Redis))
            || (pioneer && data.engine.is_some())
            || data.live_host.as_ref().is_some_and(|name| {
                !pioneer || name.len() > 256 || name.chars().any(char::is_control)
            })
            || data.version.len() > 128
            || data.version.chars().any(char::is_control)
            || data.rows.iter().any(|r| {
                let allowed = match r.kind {
                    Kind::More | Kind::Bookmark => true,
                    Kind::Group
                    | Kind::Server
                    | Kind::Ubuntu
                    | Kind::Linux
                    | Kind::Docker
                    | Kind::Mac => pioneer,
                    _ => !pioneer,
                };
                !allowed
                    || r.level > 3
                    || r.label.len() > 1024
                    || r.label.chars().any(char::is_control)
            })
        {
            return None;
        }
        if pioneer && data.live_host.is_none() {
            // Resolve the active host on receipt, not on each status-bar frame.
            data.live_host = data
                .rows
                .iter()
                .find(|row| row.kind.is_server() && row.live && row.selected)
                .map(|row| row.label.clone());
        }
        Some(data)
    }
}

pub(super) struct Navigator {
    data: Snapshot,
    pub(super) visible: bool,
    pub(super) selected: bool,
    pioneer: bool,
    scroll: UniformListScrollHandle,
}

impl Navigator {
    fn scope(&self) -> &'static str {
        if self.pioneer { "pioneer" } else { "nexus" }
    }
}

#[derive(Clone, Copy)]
enum Command {
    Files,
    Tree,
    Tool(&'static str),
    Row(usize, bool),
}

impl Workbench {
    const NEXUS_HEADER: f32 = 38.;

    pub(in crate::workbench) fn nexus_header_height(&self) -> f32 {
        if self.nexus_navigation().is_some() {
            Self::NEXUS_HEADER
        } else {
            0.
        }
    }

    pub(super) fn module_tree_capability(&self) -> Option<&'static str> {
        let view = self.modules.view.as_ref()?;
        let capability = match view.module.as_str() {
            PIONEER => "pioneerNavigator",
            NEXUS => "nexusNavigator",
            _ => return None,
        };
        (!view.closed
            && self.workspace_trust.is_trusted()
            && self.modules.installed.iter().any(|item| {
                item.enabled && item.manifest.id == view.module && rail::is_builtin(item)
            }))
        .then_some(capability)
    }

    pub(super) fn receive_module_tree(&mut self, message: Value, cx: &mut Context<Self>) {
        let Some(capability) = self.module_tree_capability() else {
            return;
        };
        let pioneer = capability == "pioneerNavigator";
        let Some(snapshot) = Snapshot::parse(message, pioneer) else {
            return;
        };
        let Some(view) = self.modules.view.as_mut() else {
            return;
        };
        if let Some(nav) = &mut view.navigator {
            if snapshot.revision <= nav.data.revision {
                return;
            }
            // Follow a jump from a saved query, but leave manual scrolling
            // alone when an unrelated toolbar or document update arrives.
            if let Some(index) = snapshot.rows.iter().position(|row| row.selected)
                && !nav
                    .data
                    .rows
                    .get(index)
                    .is_some_and(|old| old.selected && old.label == snapshot.rows[index].label)
            {
                nav.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
            }
            nav.data = snapshot;
        } else {
            view.navigator = Some(Navigator {
                data: snapshot,
                pioneer,
                visible: true,
                selected: true,
                scroll: UniformListScrollHandle::new(),
            });
        }
        cx.notify();
    }

    fn nexus_navigation(&self) -> Option<&Navigator> {
        self.navigator_view()?.navigator.as_ref()
    }

    pub(in crate::workbench) fn pioneer_host(&self) -> Option<&str> {
        if !self.workspace_trust.is_trusted() {
            return None;
        }
        self.nexus_navigation()?
            .data
            .live_host
            .as_deref()
            .filter(|name| !name.is_empty())
    }

    fn nexus_navigation_mut(&mut self) -> Option<&mut Navigator> {
        let view = self.navigator_view()?;
        view.navigator.as_ref()?;
        let handle = view.handle.clone();
        self.modules
            .view
            .iter_mut()
            .chain(
                self.modules
                    .sessions
                    .iter_mut()
                    .filter_map(|session| session.view.as_mut()),
            )
            .find(|view| view.handle == handle)?
            .navigator
            .as_mut()
    }

    pub(in crate::workbench) fn nexus_tree_selected(&self) -> bool {
        self.nexus_navigation().is_some_and(|nav| nav.selected)
    }

    pub(in crate::workbench) fn select_nexus_tree(&mut self, selected: bool) {
        if let Some(nav) = self.nexus_navigation_mut() {
            nav.selected = selected;
        }
    }

    pub(in crate::workbench) fn set_nexus_visibility(&mut self, visible: bool) -> bool {
        let Some(nav) = self.nexus_navigation_mut() else {
            return false;
        };
        nav.visible = visible;
        true
    }

    fn nexus_activate(
        &mut self,
        handle: &str,
        revision: u64,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.navigator_view().filter(|v| v.handle == handle) else {
            return;
        };
        let Some(nav) = &view.navigator else { return };
        if !self.workspace_trust.is_trusted() || !nav.visible {
            return;
        }
        match command {
            Command::Files => {
                self.module_show_files(if nav.pioneer { PIONEER } else { NEXUS }, window, cx)
            }
            Command::Tree => {
                self.select_nexus_tree(true);
                self.focus_webview_panel(handle, window, cx);
                cx.notify();
            }
            _ if revision != nav.data.revision || !nav.selected => return,
            _ => {
                let kind = if nav.pioneer {
                    "pioneer_navigation"
                } else {
                    "nexus_navigation"
                };
                let mut message = json!({"kind":kind,"revision":revision});
                match command {
                    Command::Tool(name) => message["tool"] = json!(name),
                    Command::Row(index, menu) if index < nav.data.rows.len() => {
                        message["row"] = json!(index);
                        message["menu"] = json!(menu);
                    }
                    _ => return,
                }
                if let Err(error) = self.post_module_panel_to(handle, message) {
                    self.notify_error(error);
                    cx.notify();
                }
            }
        }
    }

    pub(in crate::workbench) fn nexus_sidebar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let view = self.navigator_view()?;
        let nav = view.navigator.as_ref()?;
        let panel = Panel {
            workbench: self,
            nav,
            handle: view.handle.clone().into(),
        };
        let header = panel.switch(cx);
        let scope = nav.scope();
        let body = if nav.selected {
            panel.body(cx)
        } else {
            self.side_bar_view(window, cx)
        };
        Some(
            self.action_bar(scope, true, self.side_bar_frame(), cx)
                .min_w_0()
                .overflow_hidden()
                .debug_selector(move || format!("{scope}-sidebar"))
                .text_color(self.foreground_or("sideBar.foreground"))
                .child(header)
                .child(body),
        )
    }
}

struct Panel<'a> {
    workbench: &'a Workbench,
    nav: &'a Navigator,
    handle: SharedString,
}

impl Panel<'_> {
    fn button(
        &self,
        id: String,
        label: &str,
        command: Command,
        cx: &mut Context<Workbench>,
    ) -> Stateful<Div> {
        let handle = self.handle.clone();
        let revision = self.nav.data.revision;
        let activate =
            move |w: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>| {
                w.nexus_activate(&handle, revision, command, window, cx);
            };
        let click = activate.clone();
        let keyboard = activate.clone();
        let entity = cx.entity().downgrade();
        let name = SharedString::from(id);
        let w = self.workbench;
        let button = div()
            .id(name.clone())
            .role(Role::Button)
            .aria_label(label.to_owned())
            .flex()
            .items_center()
            .min_w_0()
            .gap(px(6.))
            .rounded(px(7.))
            .cursor_pointer()
            .hover(|s| s.bg(w.color("list.hoverBackground")))
            .active(|s| s.opacity(0.72))
            .on_click(cx.listener(move |w, _, window, cx| click(w, window, cx)))
            .on_key_down(
                cx.listener(move |w, event: &gpui::KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        keyboard(w, window, cx);
                    }
                }),
            )
            .on_a11y_action(Action::Click, move |_, window, cx| {
                let _ = entity.update(cx, |w, cx| activate(w, window, cx));
            });
        w.action_bar_item_with_tab_stop(self.nav.scope(), &name, true, button, cx)
            .debug_selector(move || name.to_string())
    }

    fn tool(
        &self,
        key: &str,
        icon: &str,
        title: &str,
        command: Command,
        cx: &mut Context<Workbench>,
    ) -> Stateful<Div> {
        let w = self.workbench;
        self.button(format!("{}-{key}", self.nav.scope()), title, command, cx)
            .size(px(26.))
            .flex_none()
            .justify_center()
            .relative()
            .child(w.icon(icon, 18., 16., w.foreground_or("sideBar.foreground")))
            .child(w.hover_target(
                SharedString::from(format!("{}-tip-{key}", self.nav.scope())),
                HoverContent::Text(title.into()),
                HoverOptions::mouse(),
            ))
    }

    fn switch(&self, cx: &mut Context<Workbench>) -> Div {
        let w = self.workbench;
        div()
            .h(px(Workbench::NEXUS_HEADER))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(8.))
            .text_size(px(13.))
            .children([false, true].into_iter().map(|tree| {
                let (module, name) = if self.nav.pioneer {
                    (PIONEER, "Pioneer")
                } else {
                    (NEXUS, "Hubble")
                };
                let (key, label, command) = if tree {
                    ("tree", name, Command::Tree)
                } else {
                    ("files", tr("Files", "Файлы"), Command::Files)
                };
                let selected = if tree {
                    self.nav.selected
                } else {
                    !self.nav.selected && w.side_bar_view == SideBarView::Explorer
                };
                let color = w.foreground_or(if selected {
                    "modernActivityBarItem.activeForeground"
                } else {
                    "descriptionForeground"
                });
                self.button(format!("{}-{key}", self.nav.scope()), label, command, cx)
                    .flex_1()
                    .justify_center()
                    .h(px(29.))
                    .px(px(3.))
                    .text_color(color)
                    .when(selected, |b| {
                        b.bg(w.color("modernActivityBarItem.activeBackground"))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(if tree {
                        w.module_icon(module, label, 17., color)
                    } else {
                        w.icon("folder", 17., 16., color).into_any_element()
                    })
                    .child(div().min_w_0().truncate().child(label))
            }))
    }

    fn body(&self, cx: &mut Context<Workbench>) -> Div {
        let w = self.workbench;
        let data = &self.nav.data;
        let title = div()
            .flex_none()
            .flex()
            .items_center()
            .h(px(39.))
            .pl(px(12.))
            .pr(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family("JDE Halo Display")
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.))
                    .child(tr("Connections", "Подключения")),
            )
            .child(self.tool(
                "add",
                "add",
                tr("New Connection", "Новое подключение"),
                Command::Tool("add"),
                cx,
            ))
            .when(data.engine.is_some() || self.nav.pioneer, |row| {
                row.child(self.tool(
                    "refresh",
                    "refresh",
                    tr("Refresh", "Обновить"),
                    Command::Tool("refresh"),
                    cx,
                ))
            })
            .child(self.tool(
                "settings",
                "ellipsis",
                tr("More", "Ещё"),
                Command::Tool("settings"),
                cx,
            ));
        let handle = self.handle.clone();
        let list = uniform_list(
            if self.nav.pioneer {
                "pioneer-rows"
            } else {
                "nexus-rows"
            },
            data.rows.len(),
            cx.processor(move |w, range: std::ops::Range<usize>, _, cx| {
                let Some(nav) = w.nexus_navigation() else {
                    return Vec::new();
                };
                let panel = Panel {
                    workbench: w,
                    nav,
                    handle: handle.clone(),
                };
                range
                    .filter_map(|index| {
                        nav.data
                            .rows
                            .get(index)
                            .map(|row| panel.row(index, row, cx))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.nav.scroll)
        .flex_1()
        .min_h_0()
        .w_full();
        let muted = w.foreground_or("descriptionForeground");
        let empty = !data
            .rows
            .iter()
            .any(|r| r.kind.is_server() || matches!(r.kind, Kind::Mongo | Kind::Redis));
        let mut body = w
            .side_bar_frame()
            .min_w_0()
            .text_size(px(13.))
            .child(title)
            .when(self.nav.pioneer, |body| {
                let label = tr("Find Server", "Найти сервер");
                body.child(
                    self.button("pioneer-search".into(), label, Command::Tool("search"), cx)
                        .flex_none()
                        .h(px(30.))
                        .mx(px(9.))
                        .mb(px(8.))
                        .px(px(9.))
                        .border_1()
                        .border_color(w.color("input.border"))
                        .bg(w.color("input.background"))
                        .text_color(muted)
                        .child(w.icon("search", 16., 15., muted))
                        .child(div().min_w_0().truncate().child(label)),
                )
            })
            .when(empty, |body| {
                body.child(
                    div()
                        .flex_none()
                        .px(px(14.))
                        .pt(px(4.))
                        .pb(px(13.))
                        .text_color(muted)
                        .child(tr("No connections yet", "Пока нет подключений")),
                )
            })
            .child(list);
        if data.engine != Some(Kind::Redis) {
            let (key, icon, text) = if self.nav.pioneer {
                ("keys", "key", tr("SSH Keys", "Ключи SSH"))
            } else {
                (
                    "history",
                    "history",
                    tr("Query History", "История запросов"),
                )
            };
            let footer = self
                .button(
                    format!("{}-{key}", self.nav.scope()),
                    text,
                    Command::Tool(key),
                    cx,
                )
                .flex_none()
                .h(px(32.))
                .mx(px(7.))
                .px(px(7.))
                .text_color(muted)
                .child(w.icon(icon, 17., 16., muted))
                .child(div().flex_1().truncate().child(text))
                .when(self.nav.pioneer, |footer| {
                    footer.child(w.icon("chevron-right", 16., 14., muted))
                });
            body = body.child(footer);
        }
        if let Some(engine) = data.engine {
            let label = if engine == Kind::Redis {
                "Redis"
            } else {
                "MongoDB"
            };
            body = body.child(
                div()
                    .flex_none()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(14.))
                    .pr(px(7.))
                    .text_color(muted)
                    .child(self.live_dot())
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(format!("{label} {}", data.version)),
                    )
                    .when(data.read_only, |row| {
                        row.child(w.icon("lock", 17., 14., muted))
                    })
                    .child(self.tool(
                        "disconnect",
                        "debug-disconnect",
                        tr("Disconnect", "Отключиться"),
                        Command::Tool("disconnect"),
                        cx,
                    )),
            );
        }
        body.pb(px(6.))
    }

    fn live_dot(&self) -> Div {
        div().size(px(6.)).flex_none().rounded_full().bg(self
            .workbench
            .color("modernActivityBarItem.activeForeground"))
    }

    fn row(&self, index: usize, row: &Row, cx: &mut Context<Workbench>) -> Div {
        let w = self.workbench;
        let muted = w.foreground_or("descriptionForeground");
        let accent = w.foreground_or("modernActivityBarItem.activeForeground");
        let color =
            if row.selected || matches!(row.kind, Kind::More | Kind::Previous | Kind::Create) {
                accent
            } else {
                w.foreground_or("sideBar.foreground")
            };
        let text = SharedString::from(row.label.clone());
        // The folded branch uses a 12 pt chevron and a 6 pt gap. Reserve the
        // same slot on leaves so their icons step inward from their parent.
        let indent = 4. + 12. * row.level as f32 + if row.expanded.is_none() { 18. } else { 0. };
        let mut button = self
            .button(
                format!("{}-item-{index}", self.nav.scope()),
                &text,
                Command::Row(index, false),
                cx,
            )
            .flex_1()
            .h_full()
            .pl(px(indent))
            .pr(px(5.))
            .text_color(color)
            .when(row.selected, |b| {
                b.bg(w.color("modernActivityBarItem.activeBackground"))
            })
            .when(
                matches!(row.kind, Kind::Saved | Kind::Group) || row.selected,
                |b| b.font_weight(FontWeight::SEMIBOLD),
            );
        if let Some(expanded) = row.expanded {
            button = button.aria_expanded(expanded).child(w.icon(
                if expanded {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                12.,
                12.,
                muted,
            ));
        }
        if row.kind != Kind::Saved {
            button = button.child(self.row_icon(row.kind));
        }
        button = button
            .child(
                div()
                    .relative()
                    .min_w_0()
                    .truncate()
                    .flex_1()
                    .child(text.clone())
                    .child(w.cut_off_text_hover(
                        (
                            if self.nav.pioneer {
                                "pioneer-name"
                            } else {
                                "nexus-name"
                            },
                            index,
                        ),
                        text,
                        HoverOptions::mouse(),
                    )),
            )
            .when(row.live, |b| b.child(self.live_dot()))
            .when(row.locked, |b| b.child(w.icon("lock", 14., 13., muted)))
            .when_some(row.count, |b, count| {
                b.child(
                    div()
                        .text_size(px(12.))
                        .text_color(muted)
                        .child(count.to_string()),
                )
            });
        let mut line = div()
            .w_full()
            .min_w_0()
            .h(px(29.))
            .flex()
            .items_center()
            .px(px(6.))
            .py(px(1.))
            .child(button);
        let menu = match row.kind {
            kind if kind.is_server() || matches!(kind, Kind::Mongo | Kind::Redis) => {
                Some(tr("Connection Settings", "Настройки подключения"))
            }
            Kind::Saved => Some(tr("Manage Queries", "Управление запросами")),
            _ => None,
        };
        if let Some(title) = menu {
            line = line.child(self.tool(
                &format!("menu-{index}"),
                "ellipsis",
                title,
                Command::Row(index, true),
                cx,
            ));
        }
        line
    }

    fn row_icon(&self, kind: Kind) -> AnyElement {
        static MONGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("../../../../../../modules/nexus/ui/mongodb.svg").to_vec(),
            ))
        });
        static REDIS: LazyLock<Arc<Image>> = LazyLock::new(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("../../../../../../modules/nexus/ui/redis.svg").to_vec(),
            ))
        });
        let icon = match kind {
            Kind::Mongo | Kind::Redis => {
                return img(if kind == Kind::Mongo {
                    MONGO.clone()
                } else {
                    REDIS.clone()
                })
                .size(px(18.))
                .flex_none()
                .into_any_element();
            }
            Kind::Group => "folder",
            Kind::Server => "server",
            Kind::Ubuntu => "terminal-ubuntu",
            Kind::Linux => "terminal-linux",
            Kind::Docker => "server-environment",
            Kind::Mac => "vm",
            Kind::Database => "database",
            Kind::Collections => "folder-opened",
            Kind::Views | Kind::View => "eye",
            Kind::Collection => "table",
            Kind::Bookmark => "bookmark",
            Kind::More => "chevron-down",
            Kind::Previous => "chevron-up",
            Kind::Create => "add",
            Kind::Saved => "book",
        };
        let tint = match kind {
            Kind::Group | Kind::Linux => "charts.yellow",
            Kind::Ubuntu => "charts.orange",
            Kind::Docker | Kind::Server => "charts.blue",
            Kind::Bookmark if self.nav.pioneer => "charts.purple",
            _ => "descriptionForeground",
        };
        self.workbench
            .icon(icon, 16., 15., self.workbench.foreground_or(tint))
            .into_any_element()
    }
}
