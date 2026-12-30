//! The workbench owns the sidebar and its sash. Signed modules supply
//! display rows, never commands, HTML, paths to icons or executable callbacks.
mod cassini;

use super::{
    Workbench,
    manager::{BURAN, CASSINI, HORIZON, MISSION, NEXUS, PIONEER},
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
    Container,
    Image,
    Volume,
    Network,
    Build,
    Compose,
    Project,
    Overview,
    Runtime,
    Today,
    AllTasks,
    Favorite,
    Sprint,
    Backlog,
    Completed,
    Label,
    Task,
    Settings,
    Board,
    Webtab,
    History,
    Download,
    Dom,
    Style,
    Code,
    Profile,
    Search,
    Page,
    Outline,
    Document,
}

impl Kind {
    fn is_server(self) -> bool {
        matches!(
            self,
            Self::Server | Self::Ubuntu | Self::Linux | Self::Docker | Self::Mac
        )
    }
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum TaskStatus {
    Todo,
    Doing,
    Review,
    Done,
    Canceled,
}

impl TaskStatus {
    fn appearance(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Todo => (
                "circle-outline",
                "descriptionForeground",
                tr("To Do", "К выполнению"),
            ),
            Self::Doing => ("clock", "charts.yellow", tr("In Progress", "В работе")),
            Self::Review => ("eye", "charts.purple", tr("In Review", "На проверке")),
            Self::Done => ("pass", "charts.green", tr("Done", "Готово")),
            Self::Canceled => (
                "circle-slash",
                "descriptionForeground",
                tr("Canceled", "Отменено"),
            ),
        }
    }
}

// Accept only a solid RGB swatch. Module input never controls the surrounding
// label, selection colors, icon paths or the transparency of a row.
fn label_color<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<u32>, D::Error> {
    let Some(value) = Option::<String>::deserialize(de)? else {
        return Ok(None);
    };
    value
        .strip_prefix('#')
        .filter(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .map(Some)
        .ok_or_else(|| serde::de::Error::custom("invalid label color"))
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
    status: Option<TaskStatus>,
    #[serde(default, deserialize_with = "label_color")]
    color: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    revision: u64,
    rows: Vec<Row>,
    engine: Option<Kind>,
    live_host: Option<String>,
    #[serde(default)]
    remote_docker: bool,
    #[serde(skip)]
    compose_group: Option<usize>,
    #[serde(default)]
    version: String,
    #[serde(default)]
    read_only: bool,
    #[serde(skip)]
    document: Option<Box<cassini::Document>>,
}

impl Snapshot {
    fn parse(mut value: Value, module: &str) -> Option<Self> {
        // 32 connections + four branches of 120 entries and their paging controls.
        if value["rows"].as_array()?.len() > 544 {
            return None;
        }
        let document = if module == CASSINI {
            Some(Box::new(cassini::Document::parse(&mut value)?))
        } else {
            None
        };
        let mut data: Self = serde_json::from_value(value).ok()?;
        data.document = document;
        if data.revision == 0
            || (data.remote_docker && (module != BURAN || data.live_host.is_none()))
            || !matches!(data.engine, None | Some(Kind::Mongo | Kind::Redis))
            || (module != NEXUS && data.engine.is_some())
            || data.live_host.as_ref().is_some_and(|name| {
                !matches!(module, PIONEER | BURAN)
                    || name.len() > 256
                    || name.chars().any(char::is_control)
            })
            || data.version.len() > 128
            || data.version.chars().any(char::is_control)
            || data.rows.iter().any(|r| {
                let allowed = match r.kind {
                    kind if module == CASSINI => matches!(
                        kind,
                        Kind::Page
                            | Kind::Outline
                            | Kind::Document
                            | Kind::Bookmark
                            | Kind::Search
                            | Kind::Group
                            | Kind::More
                            | Kind::Previous
                    ),
                    Kind::Page | Kind::Outline | Kind::Document => false,
                    kind if module == HORIZON => matches!(
                        kind,
                        Kind::Group
                            | Kind::Webtab
                            | Kind::Bookmark
                            | Kind::History
                            | Kind::Download
                            | Kind::Server
                            | Kind::Settings
                            | Kind::Search
                            | Kind::Dom
                            | Kind::Style
                            | Kind::Code
                            | Kind::Profile
                            | Kind::Create
                            | Kind::More
                    ),
                    Kind::Webtab
                    | Kind::History
                    | Kind::Download
                    | Kind::Dom
                    | Kind::Style
                    | Kind::Code
                    | Kind::Profile => false,
                    Kind::More => true,
                    Kind::Bookmark => module != MISSION,
                    Kind::Group => matches!(module, PIONEER | BURAN | MISSION),
                    Kind::Server | Kind::Docker => matches!(module, PIONEER | BURAN),
                    Kind::Overview => matches!(module, BURAN | MISSION),
                    Kind::Create => matches!(module, NEXUS | MISSION),
                    Kind::Today
                    | Kind::AllTasks
                    | Kind::Favorite
                    | Kind::Sprint
                    | Kind::Backlog
                    | Kind::Completed
                    | Kind::Label
                    | Kind::Task
                    | Kind::Settings
                    | Kind::Board
                    | Kind::Search => module == MISSION,
                    Kind::Ubuntu | Kind::Linux | Kind::Mac => module == PIONEER,
                    Kind::Container
                    | Kind::Image
                    | Kind::Volume
                    | Kind::Network
                    | Kind::Build
                    | Kind::Compose
                    | Kind::Project
                    | Kind::Runtime => module == BURAN,
                    _ => module == NEXUS,
                };
                !allowed
                    || (r.status.is_some() && r.kind != Kind::Task)
                    || (r.color.is_some() && r.kind != Kind::Label)
                    || r.level > 3
                    || r.label.len() > 1024
                    || r.label.chars().any(char::is_control)
            })
        {
            return None;
        }
        if module == BURAN {
            data.compose_group = data.rows.iter().position(|row| row.kind == Kind::Group);
        }
        if module == PIONEER && data.live_host.is_none() {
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
    module: &'static str,
    scroll: UniformListScrollHandle,
    cassini: Option<cassini::Layout>,
}

impl Navigator {
    fn scope(&self) -> &'static str {
        match self.module {
            BURAN => "buran",
            CASSINI => "cassini",
            HORIZON => "horizon",
            MISSION => "mission",
            PIONEER => "pioneer",
            _ => "nexus",
        }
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

    fn active_tree_module(&self) -> Option<&'static str> {
        let view = self.modules.view.as_ref()?;
        let module = match view.module.as_str() {
            PIONEER => PIONEER,
            BURAN => BURAN,
            CASSINI => CASSINI,
            HORIZON => HORIZON,
            MISSION => MISSION,
            NEXUS => NEXUS,
            _ => return None,
        };
        (!view.closed
            && self.workspace_trust.is_trusted()
            && self.modules.installed.iter().any(|item| {
                item.enabled && item.manifest.id == view.module && rail::is_builtin(item)
            }))
        .then_some(module)
    }

    pub(super) fn module_tree_capability(&self) -> Option<&'static str> {
        match self.active_tree_module()? {
            BURAN => Some("buranNavigator"),
            CASSINI => Some("cassiniNavigator"),
            HORIZON => Some("horizonNavigator"),
            MISSION => Some("missionNavigator"),
            PIONEER => Some("pioneerNavigator"),
            _ => Some("nexusNavigator"),
        }
    }

    pub(super) fn receive_module_tree(&mut self, message: Value, cx: &mut Context<Self>) {
        let Some(module) = self.active_tree_module() else {
            return;
        };
        if module == CASSINI
            && !self.modules.running.as_ref().is_some_and(|job| {
                job.module.as_deref() == Some(CASSINI)
                    && job.project.is_some()
                    && job.project.as_deref() == self.cassini_project()
            })
        {
            return;
        }
        if let Some(nav) = self
            .modules
            .view
            .as_ref()
            .and_then(|view| view.navigator.as_ref())
            && message["revision"]
                .as_u64()
                .is_none_or(|revision| revision <= nav.data.revision)
        {
            return;
        }
        let Some(snapshot) = Snapshot::parse(message, module) else {
            return;
        };
        let Some(view) = self.modules.view.as_mut() else {
            return;
        };
        let title = snapshot.document.as_ref().map(|doc| doc.title.clone());
        if let Some(nav) = &mut view.navigator {
            if snapshot
                .document
                .as_ref()
                .map(|doc| (doc.section, &doc.title))
                != nav
                    .data
                    .document
                    .as_ref()
                    .map(|doc| (doc.section, &doc.title))
            {
                nav.scroll = UniformListScrollHandle::new();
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
                nav.scroll.scroll_to_item(
                    snapshot
                        .document
                        .as_ref()
                        .map_or(index, |doc| doc.slot(index)),
                    ScrollStrategy::Nearest,
                );
            }
            nav.data = snapshot;
        } else {
            let scroll = UniformListScrollHandle::new();
            if let Some(doc) = &snapshot.document
                && let Some(index) = snapshot.rows.iter().position(|row| row.selected)
            {
                scroll.scroll_to_item(doc.slot(index), ScrollStrategy::Nearest);
            }
            view.navigator = Some(Navigator {
                data: snapshot,
                module,
                visible: true,
                selected: true,
                scroll,
                cassini: (module == CASSINI).then(cassini::Layout::default),
            });
        }
        if let Some(title) = title {
            let handle = view.handle.clone();
            if let Some(panel) = self.webview_panel_mut(&handle)
                && panel.title != title
            {
                panel.title = title;
                if let Some(webview) = &mut panel.webview {
                    webview.send("set-title", json!(panel.title));
                }
                self.editors_changed(cx);
            }
        }
        cx.notify();
    }

    fn nexus_navigation(&self) -> Option<&Navigator> {
        self.navigator_view()?.navigator.as_ref()
    }

    pub(in crate::workbench) fn module_connection_status(
        &self,
    ) -> Option<(&'static str, &'static str, &str)> {
        if !self.workspace_trust.is_trusted() {
            return None;
        }
        let nav = self.nexus_navigation()?;
        if let Some(document) = &nav.data.document {
            return Some(("lock", "Cassini", &document.status));
        }
        let host = nav
            .data
            .live_host
            .as_deref()
            .filter(|name| !name.is_empty())?;
        match nav.module {
            PIONEER => Some(("remote", "SSH", host)),
            BURAN => Some(("server-environment", "Docker", host)),
            _ => None,
        }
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
            Command::Files => self.module_show_files(nav.module, window, cx),
            Command::Tree => {
                self.select_nexus_tree(true);
                self.focus_webview_panel(handle, window, cx);
                cx.notify();
            }
            _ if revision != nav.data.revision || !nav.selected => return,
            _ => {
                let kind = match nav.module {
                    PIONEER => "pioneer_navigation",
                    BURAN => "buran_navigation",
                    CASSINI => "cassini_navigation",
                    HORIZON => "horizon_navigation",
                    MISSION => "mission_navigation",
                    _ => "nexus_navigation",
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
            if let Some(document) = &nav.data.document {
                panel.cassini_body(document, cx)
            } else {
                panel.body(cx)
            }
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
                let module = self.nav.module;
                let name = match module {
                    BURAN => "Buran",
                    CASSINI => "Cassini",
                    HORIZON => "Horizon",
                    MISSION => "Mission",
                    PIONEER => "Pioneer",
                    _ => "Hubble",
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
        let buran = self.nav.module == BURAN;
        let mission = self.nav.module == MISSION;
        let horizon = self.nav.module == HORIZON;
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
                    .child(if horizon {
                        "Horizon"
                    } else if mission {
                        tr("Tasks", "Задачи")
                    } else if buran {
                        tr("Resources", "Ресурсы")
                    } else {
                        tr("Connections", "Подключения")
                    }),
            )
            .when(data.compose_group.is_none() && !data.remote_docker, |row| {
                row.child(self.tool(
                    "add",
                    "add",
                    if horizon {
                        tr("New Tab", "Новая вкладка")
                    } else if mission {
                        tr("New Task", "Новая задача")
                    } else if buran {
                        tr("Add Compose Project", "Добавить проект Compose")
                    } else {
                        tr("New Connection", "Новое подключение")
                    },
                    Command::Tool(if horizon { "new" } else { "add" }),
                    cx,
                ))
            })
            .when(mission, |row| {
                row.child(self.tool(
                    "search",
                    "search",
                    tr("Find Task", "Найти задачу"),
                    Command::Tool("search"),
                    cx,
                ))
            })
            .when(
                !mission && !horizon && (data.engine.is_some() || self.nav.module != NEXUS),
                |row| {
                    row.child(self.tool(
                        "refresh",
                        "refresh",
                        tr("Refresh", "Обновить"),
                        Command::Tool("refresh"),
                        cx,
                    ))
                },
            )
            .when(!buran && !mission, |row| {
                row.child(self.tool(
                    "settings",
                    "ellipsis",
                    tr("More", "Ещё"),
                    Command::Tool(if horizon { "options" } else { "settings" }),
                    cx,
                ))
            });
        let handle = self.handle.clone();
        // The inspector replaces Horizon's library, including its two profile actions.
        // Keep original row indices so either view routes clicks to the published snapshot.
        let scroll_count = match data.rows.as_slice() {
            [rows @ .., profile, settings]
                if horizon && profile.kind == Kind::Profile && settings.kind == Kind::Settings =>
            {
                rows.len()
            }
            rows => rows.len(),
        };
        let list = uniform_list(
            match self.nav.module {
                BURAN => "buran-rows",
                HORIZON => "horizon-rows",
                MISSION => "mission-rows",
                PIONEER => "pioneer-rows",
                _ => "nexus-rows",
            },
            scroll_count,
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
        let empty = !horizon
            && !buran
            && !mission
            && !data
                .rows
                .iter()
                .any(|r| r.kind.is_server() || matches!(r.kind, Kind::Mongo | Kind::Redis));
        let mut body = w
            .side_bar_frame()
            .min_w_0()
            .text_size(px(13.))
            .when(buran, |body| body.child(self.docker_context(cx)))
            .child(title)
            .when(self.nav.module == PIONEER, |body| {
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
        if horizon {
            for (index, row) in data.rows.iter().enumerate().skip(scroll_count) {
                body = body.child(self.row(index, row, cx).flex_none());
            }
        } else if data.engine != Some(Kind::Redis) {
            let (key, icon, text) = if mission {
                (
                    "settings",
                    "settings-gear",
                    tr("Mission Settings", "Настройки Mission"),
                )
            } else if buran {
                (
                    "settings",
                    "settings-gear",
                    tr("Buran Settings", "Настройки Buran"),
                )
            } else if self.nav.module == PIONEER {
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
                .when(self.nav.module != NEXUS, |footer| {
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

    fn docker_context(&self, cx: &mut Context<Workbench>) -> Stateful<Div> {
        let w = self.workbench;
        let muted = w.foreground_or("descriptionForeground");
        let live = self
            .nav
            .data
            .live_host
            .as_deref()
            .filter(|host| !host.is_empty());
        let name = live.unwrap_or(tr("This Mac", "Этот Mac"));
        let label = format!("{} · {name}", tr("Docker Context", "Контекст Docker"));
        self.button("buran-context".into(), &label, Command::Tool("context"), cx)
            .flex_none()
            .mx(px(8.))
            .my(px(6.))
            .h(px(52.))
            .px(px(9.))
            .border_1()
            .border_color(w.color("input.border"))
            .bg(w.color("input.background"))
            .child(w.icon("vm", 20., 18., w.foreground_or("sideBar.foreground")))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.to_owned()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .text_size(px(12.))
                            .text_color(muted)
                            .child(self.live_dot().when(live.is_none(), |dot| dot.bg(muted)))
                            .child(div().min_w_0().truncate().child(if live.is_some() {
                                "Docker Engine"
                            } else {
                                tr("Disconnected", "Нет подключения")
                            })),
                    ),
            )
            .child(w.icon("chevron-down", 15., 14., muted))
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
        let compact = matches!(self.nav.module, BURAN | MISSION | HORIZON | CASSINI);
        let indent = if row.kind == Kind::Dom {
            2.
        } else if compact {
            7. + 12. * row.level as f32
        } else {
            4. + 12. * row.level as f32 + if row.expanded.is_none() { 18. } else { 0. }
        };
        let accessible_label = row
            .status
            .map(|status| format!("{text} · {}", status.appearance().2));
        let mut button = self
            .button(
                format!("{}-item-{index}", self.nav.scope()),
                accessible_label.as_deref().unwrap_or(&text),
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
        if let Some(expanded) = row.expanded
            && row.kind != Kind::Dom
        {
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
        if row.kind != Kind::Saved && !(compact && row.kind == Kind::Group) {
            button = button.child(self.row_icon(row));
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
                            match self.nav.module {
                                BURAN => "buran-name",
                                CASSINI => "cassini-name",
                                HORIZON => "horizon-name",
                                MISSION => "mission-name",
                                PIONEER => "pioneer-name",
                                _ => "nexus-name",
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
                        .text_color(if compact && row.selected {
                            accent
                        } else {
                            muted
                        })
                        .when(compact, |badge| {
                            badge
                                .bg(w.color("modernActivityBarItem.activeBackground"))
                                .px(px(6.))
                                .rounded(px(7.))
                        })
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
            .py(px(1.));
        if row.kind == Kind::Dom {
            line = line.pl(px(6. + 12. * row.level as f32));
            if let Some(expanded) = row.expanded {
                line = line.child(
                    self.tool(
                        &format!("fold-{index}"),
                        if expanded {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        if expanded {
                            tr("Collapse", "Свернуть")
                        } else {
                            tr("Expand", "Развернуть")
                        },
                        Command::Row(index, true),
                        cx,
                    )
                    .aria_expanded(expanded),
                );
            } else {
                line = line.child(div().flex_none().w(px(26.)));
            }
        }
        line = line.child(button);
        if self.nav.module == BURAN {
            return line.when(self.nav.data.compose_group == Some(index), |line| {
                line.child(self.tool(
                    "add",
                    "add",
                    tr("Add Compose Project", "Добавить проект Compose"),
                    Command::Tool("add"),
                    cx,
                ))
            });
        }
        if self.nav.module == HORIZON {
            return line.when(row.kind == Kind::Webtab, |line| {
                line.child(self.tool(
                    &format!("close-{index}"),
                    "close",
                    tr("Close Tab", "Закрыть вкладку"),
                    Command::Row(index, true),
                    cx,
                ))
            });
        }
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

    fn row_icon(&self, row: &Row) -> AnyElement {
        let kind = row.kind;
        if let Some(color) = row.color {
            return div()
                .size(px(16.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(9.)).rounded_full().bg(gpui::rgb(color)))
                .into_any_element();
        }
        if let Some(status) = row.status {
            let (icon, tint, _) = status.appearance();
            return self
                .workbench
                .icon(icon, 16., 15., self.workbench.foreground_or(tint))
                .into_any_element();
        }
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
            Kind::Page | Kind::Document => "file",
            Kind::Outline => "list-tree",
            Kind::Webtab => "globe",
            Kind::History => "history",
            Kind::Download => "cloud-download",
            Kind::Dom => "symbol-class",
            Kind::Style => "symbol-color",
            Kind::Code => "code",
            Kind::Profile => "shield",
            Kind::Container => "package",
            Kind::Image => "layers",
            Kind::Volume => "database",
            Kind::Network => "type-hierarchy",
            Kind::Build => "tools",
            Kind::Compose | Kind::Project | Kind::Board => "project",
            Kind::Today => "calendar",
            Kind::AllTasks => "checklist",
            Kind::Favorite => "star-empty",
            Kind::Sprint => "rocket",
            Kind::Backlog => "inbox",
            Kind::Completed => "pass",
            Kind::Label => "tag",
            Kind::Task => "circle-outline",
            Kind::Settings => "settings-gear",
            Kind::Search => "search",
            Kind::Overview => "dashboard",
            Kind::Runtime => "vm",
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
            _ if matches!(self.nav.module, BURAN | MISSION) && row.selected => {
                "modernActivityBarItem.activeForeground"
            }
            Kind::Group | Kind::Linux => "charts.yellow",
            Kind::Ubuntu => "charts.orange",
            Kind::Docker | Kind::Server => "charts.blue",
            Kind::Bookmark if self.nav.module == PIONEER => "charts.purple",
            _ => "descriptionForeground",
        };
        self.workbench
            .icon(icon, 16., 15., self.workbench.foreground_or(tint))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_containers_hide_local_creation_without_matching_the_display_name() {
        let mut message = json!({"revision":1,"rows":[],"liveHost":"SSH · demo"});
        assert!(
            !Snapshot::parse(message.clone(), BURAN)
                .unwrap()
                .remote_docker
        );
        message["remoteDocker"] = json!(true);
        message["liveHost"] = json!("Atlas");
        assert!(
            Snapshot::parse(message.clone(), BURAN)
                .unwrap()
                .remote_docker
        );
        assert!(Snapshot::parse(message.clone(), PIONEER).is_none());
        message["liveHost"] = Value::Null;
        assert!(Snapshot::parse(message, BURAN).is_none());
    }

    #[test]
    fn mission_rows_accept_the_task_vocabulary_without_changing_other_modules() {
        let mut rows: Vec<Value> = [
            "group",
            "overview",
            "today",
            "alltasks",
            "favorite",
            "sprint",
            "backlog",
            "completed",
            "create",
            "settings",
            "more",
            "board",
            "search",
        ]
        .into_iter()
        .map(|kind| json!({"kind":kind,"label":kind,"level":0}))
        .collect();
        for status in ["todo", "doing", "review", "done", "canceled"] {
            rows.push(json!({"kind":"task","label":"Task","status":status,"level":1}));
        }
        rows.push(json!({"kind":"label","label":"Design","color":"#03abC9","level":1}));
        let data = Snapshot::parse(json!({"revision":1,"rows":rows}), MISSION).unwrap();
        assert_eq!(data.rows.last().unwrap().color, Some(0x03abc9));
        for module in [PIONEER, BURAN, NEXUS] {
            for kind in ["sprint", "today", "task", "label", "alltasks"] {
                let message = json!({"revision":1,"rows":[{"kind":kind,"label":kind,"level":0}]});
                assert!(Snapshot::parse(message, module).is_none());
            }
        }
    }
}
