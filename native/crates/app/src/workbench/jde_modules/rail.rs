//! JDE's shared Modules button follows activitybarPart.ts for focus and
//! globalCompositeBar.ts for menu lifetime. Only explicit pins add more buttons.
use super::{
    Installed, MANAGE, Workbench,
    manager::{
        BURAN, CASSINI, HORIZON, MISSION, NEXUS, ORBIT, PIONEER, RELAY, STRATA,
        install_buran_title, install_cassini_title, install_horizon_title, install_mission_title,
        install_nexus_title, install_orbit_title, install_pioneer_title, install_relay_title,
        install_strata_title, orbit_key,
    },
    tr,
};
use crate::{
    menus::MenuAction,
    workbench::{
        context_menu::ContextMenu,
        floating,
        hover::{HoverContent, HoverOptions},
        layout::Position,
    },
};
use gpui::{
    AnyElement, Context, Div, FontWeight, Rgba, Role, SharedString, Stateful,
    UniformListScrollHandle, Window,
    accesskit::{Action, Toggled},
    div, point,
    prelude::*,
    px, svg, uniform_list,
};

const BUTTON: &str = "jde-modules";
const ROW: f32 = 34.;
const WIDTH: f32 = 274.;
const HEADER: f32 = 36.;
const CHROME: f32 = 22. + HEADER + 15. + ROW;
// Uppercase is not a valid manifest id. This host action cannot collide with a module.
const INSTALL_ORBIT: &str = "jde.modules.installOrbit";
const INSTALL_RELAY: &str = "jde.modules.installRelay";
const INSTALL_STRATA: &str = "jde.modules.installStrata";
const INSTALL_NEXUS: &str = "jde.modules.installNexus";
const INSTALL_PIONEER: &str = "jde.modules.installPioneer";
const INSTALL_BURAN: &str = "jde.modules.installBuran";
const INSTALL_MISSION: &str = "jde.modules.installMission";
const INSTALL_HORIZON: &str = "jde.modules.installHorizon";
const INSTALL_CASSINI: &str = "jde.modules.installCassini";

fn title() -> &'static str {
    tr("Modules", "Модули")
}

pub(super) fn is_orbit(module: &Installed) -> bool {
    module.manifest.id == ORBIT
        && orbit_key().is_none_or(|key| key.eq_ignore_ascii_case(&module.public_key))
}

pub(super) fn is_builtin(module: &Installed) -> bool {
    if matches!(module.manifest.id.as_str(), HORIZON | CASSINI) {
        return super::manager::can_open_builtin(&module.manifest, &module.public_key, orbit_key());
    }
    matches!(
        module.manifest.id.as_str(),
        ORBIT | RELAY | STRATA | NEXUS | PIONEER | BURAN | MISSION
    ) && orbit_key().is_none_or(|key| key.eq_ignore_ascii_case(&module.public_key))
}

fn label(module: &Installed) -> &str {
    if is_orbit(module) {
        "Voyager · API"
    } else if module.manifest.id == RELAY && is_builtin(module) {
        "Apollo · Git"
    } else if module.manifest.id == STRATA && is_builtin(module) {
        "Kepler · SQL"
    } else if module.manifest.id == NEXUS && is_builtin(module) {
        "Hubble · NoSQL"
    } else if module.manifest.id == PIONEER && is_builtin(module) {
        "Pioneer · SSH / SFTP"
    } else if module.manifest.id == BURAN && is_builtin(module) {
        "Buran · Docker"
    } else if module.manifest.id == MISSION && is_builtin(module) {
        tr("Mission · Tasks", "Mission · Задачи")
    } else if module.manifest.id == HORIZON && is_builtin(module) {
        tr("Horizon · Browser", "Horizon · Браузер")
    } else if module.manifest.id == CASSINI && is_builtin(module) {
        tr("Cassini · Documents", "Cassini · Документы")
    } else {
        module.manifest.name.get(crate::nls::is_russian())
    }
}

fn pin_label(pinned: bool) -> &'static str {
    if pinned {
        tr("Unpin from Activity Bar", "Открепить от панели действий")
    } else {
        tr("Pin to Activity Bar", "Закрепить на панели действий")
    }
}

impl Workbench {
    // A profile may share globalState with the default profile. Pins still
    // belong to its own modules, including when a package changes publishers.
    fn module_pin_key(&self) -> String {
        let profile = self
            .user_data_profiles
            .state
            .as_ref()
            .map_or("", |state| state.current.id.as_str());
        format!("jde.modules.pinned.{profile}")
    }

    pub(super) fn restore_module_pins(&mut self) {
        self.modules.pinned.clear();
        if self.modules.installed.is_empty() {
            return;
        }
        let stored = self
            .profile_storage
            .lock()
            .unwrap()
            .get(&self.module_pin_key())
            .map(str::to_owned);
        let Some(pins) =
            stored.and_then(|s| serde_json::from_str::<Vec<(String, String)>>(&s).ok())
        else {
            return;
        };
        for (id, publisher) in pins {
            if let Some(index) = self
                .modules
                .installed
                .iter()
                .position(|m| m.manifest.id == id && m.public_key == publisher)
                && !self.modules.pinned.contains(&index)
            {
                self.modules.pinned.push(index);
            }
        }
    }

    pub(super) fn toggle_module_pin(&mut self, index: usize) -> bool {
        let pins = &mut self.modules.pinned;
        let pinned = if let Some(position) = pins.iter().position(|&i| i == index) {
            pins.remove(position);
            false
        } else {
            pins.push(index);
            true
        };
        let key = self.module_pin_key();
        if self.modules.pinned.is_empty() {
            self.profile_storage.lock().unwrap().delete(&key);
        } else {
            let identities: Vec<_> = self
                .modules
                .pinned
                .iter()
                .map(|&i| {
                    let package = &self.modules.installed[i];
                    (&package.manifest.id, &package.public_key)
                })
                .collect();
            let value = serde_json::json!(identities).to_string();
            self.profile_storage.lock().unwrap().set(&key, value);
        }
        self.modules.panorama.invalidate();
        pinned
    }

    pub(super) fn module_menu_open(&self) -> bool {
        self.context_menu
            .as_ref()
            .is_some_and(|m| m.module_menu.is_some())
    }

    pub(in crate::workbench) fn module_rail_items(
        &self,
        hover: HoverOptions,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let active = self.navigator_view().filter(|view| {
            view.navigator
                .as_ref()
                .is_some_and(|nav| nav.selected && nav.visible)
        });
        let active_pin = active.and_then(|view| {
            self.modules
                .pinned
                .iter()
                .copied()
                .find(|&i| self.modules.installed[i].manifest.id == view.module)
        });
        std::iter::once(None)
            .chain(
                self.modules
                    .pinned
                    .iter()
                    .copied()
                    .filter(|&i| self.modules.installed[i].enabled)
                    .map(Some),
            )
            .map(|index| {
                let module = index.map(|i| &self.modules.installed[i]);
                let name = module.map_or(title(), label);
                let key: SharedString = match module {
                    None => BUTTON.into(),
                    Some(module) => format!("jde-module-{}", module.manifest.id).into(),
                };
                let open = index.is_none() && self.module_menu_open();
                let selected = open
                    || index.is_none() && self.panorama_active()
                    || (active.is_some() && index.is_some() && index == active_pin);
                let color = if selected {
                    self.color("modernActivityBarItem.activeForeground")
                } else {
                    self.activity_item_foreground("activity", &key, window, cx)
                };
                let inventory = self.modules.inventory;
                let activate = move |w: &mut Workbench,
                                     window: &mut Window,
                                     cx: &mut Context<Workbench>| {
                    if let Some(index) = index {
                        if inventory == w.modules.inventory && w.modules.pinned.contains(&index) {
                            w.launch_rail_module(index, window, cx);
                        }
                    } else {
                        w.open_panorama(window, cx);
                    }
                };
                let entity = cx.entity().downgrade();
                let selector = key.clone();
                let button = div()
                    .id(key.clone())
                    .debug_selector(move || selector.to_string())
                    .role(Role::Button)
                    .aria_label(name.to_owned())
                    .when(index.is_none(), |item| {
                        item.aria_expanded(open).on_mouse_down(
                            gpui::MouseButton::Right,
                            cx.listener(|w, _, window, cx| {
                                cx.stop_propagation();
                                w.show_module_menu(window, cx);
                            }),
                        )
                    })
                    .size(px(36.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .when(selected, |item| {
                        item.bg(self.color("modernActivityBarItem.activeBackground"))
                    })
                    .hover(|style| style.bg(self.color("modernActivityBarItem.hoverBackground")))
                    .active(|style| style.opacity(0.72))
                    .cursor_pointer()
                    .child(match module {
                        Some(module) => self.module_icon(
                            if is_builtin(module) {
                                &module.manifest.id
                            } else {
                                ""
                            },
                            name,
                            23.,
                            color,
                        ),
                        None => self.icon("layers", 36., 23., color).into_any_element(),
                    })
                    .child(self.hover_target(
                        key.clone(),
                        HoverContent::Text(name.to_owned()),
                        hover,
                    ))
                    .child(self.activity_item_focus_indicator(&key, selected, cx))
                    .on_click(cx.listener(move |w, _, window, cx| activate(w, window, cx)))
                    .on_a11y_action(Action::Click, move |_, window, cx| {
                        let _ = entity.update(cx, |w, cx| activate(w, window, cx));
                    });
                self.fixed_activity_item(&key, button, cx)
            })
            .collect()
    }

    pub(in crate::workbench) fn module_document_icon(
        &self,
        path: &std::path::Path,
        height: f32,
        color: Rgba,
    ) -> Option<Div> {
        let panel = self.webview_panel(path)?;
        if !crate::webview::is_module_panel(&panel.handle) {
            return None;
        }
        if self.modules.panorama.owns(&panel.handle) {
            return Some(
                div()
                    .flex()
                    .items_center()
                    .h(px(height))
                    .child(self.icon("layers", 18., 16., color)),
            );
        }
        let view = self.modules.view_for_panel(&panel.handle)?;
        let identity = self
            .modules
            .installed
            .iter()
            .find(|module| {
                module.enabled && module.manifest.id == view.module && is_builtin(module)
            })
            .map_or("", |module| module.manifest.id.as_str());
        let icon = self.module_icon(identity, &panel.title, 16., color);
        Some(div().flex().items_center().h(px(height)).child(icon))
    }

    pub(super) fn module_icon(
        &self,
        module: &str,
        name: &str,
        size: f32,
        color: Rgba,
    ) -> AnyElement {
        let glyph: Option<&'static [u8]> = match module {
            ORBIT => Some(include_bytes!(
                "../../../../../../port/preview/icons/pebble/orbit.svg"
            )),
            RELAY => Some(include_bytes!(
                "../../../../../../port/preview/icons/pebble/relay.svg"
            )),
            STRATA => Some(include_bytes!(
                "../../../../../../port/preview/icons/pebble/strata.svg"
            )),
            NEXUS => Some(include_bytes!(
                "../../../../../../port/preview/icons/pebble/nexus.svg"
            )),
            PIONEER => Some(include_bytes!(
                "../../../../../../port/preview/icons/pebble/pioneer.svg"
            )),
            BURAN => Some(include_bytes!(
                "../../../../../../port/preview/icons/pebble/buran.svg"
            )),
            MISSION => Some(include_bytes!(
                "../../../../../../port/preview/icons/pebble/mission.svg"
            )),
            HORIZON => Some(include_bytes!(
                "../../../../../../port/preview/icons/pebble/horizon.svg"
            )),
            CASSINI => Some(include_bytes!(
                "../../../../../../port/preview/icons/pebble/cassini.svg"
            )),
            _ => None,
        };
        if let Some(glyph) = glyph {
            return svg()
                .data(glyph)
                .size(px(size))
                .flex_none()
                .text_color(color)
                .into_any_element();
        }
        // Native packages supply text, never arbitrary SVG paths or remote icons.
        div()
            .size(px(size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .border_1()
            .border_color(color)
            .text_color(color)
            .font_family("JDE Halo Display")
            .text_size(px(13.))
            .child(name.chars().take(1).collect::<String>())
            .into_any_element()
    }

    pub(super) fn launch_rail_module(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(module) = self.modules.installed.get(index).filter(|m| m.enabled) else {
            return;
        };
        let id = module.manifest.id.clone();
        let commands = &module.manifest.commands;
        let primary = match commands.as_slice() {
            [only] => Some(only),
            _ if is_builtin(module) => commands.iter().find(|c| c.id == "open"),
            _ => None,
        };
        if let Some(command) = primary {
            let command = command.id.clone();
            self.run_module(&id, &command, serde_json::json!({}), window, cx);
        } else {
            self.module_actions(&id, window, cx);
        }
    }

    fn show_module_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_hover(cx);
        let anchor = self.drawn_action_bar_item_bounds("activity", BUTTON, cx);
        let mut actions: Vec<_> = self
            .modules
            .installed
            .iter()
            .enumerate()
            .filter(|(_, module)| module.enabled)
            .map(|(index, module)| {
                let checked = self.modules.pinned.contains(&index);
                MenuAction::Command {
                    id: module.manifest.id.clone(),
                    title: label(module).to_owned(),
                    enabled: true,
                    checked,
                    alt: Some(("jde.modules.pin".into(), pin_label(checked).into())),
                }
            })
            .collect();
        if self.offers_orbit_install() {
            actions.push(MenuAction::Command {
                id: INSTALL_ORBIT.into(),
                title: install_orbit_title().into(),
                enabled: true,
                checked: false,
                alt: None,
            });
        }
        if self.offers_relay_install() {
            actions.push(MenuAction::Command {
                id: INSTALL_RELAY.into(),
                title: install_relay_title().into(),
                enabled: true,
                checked: false,
                alt: None,
            });
        }
        if self.offers_strata_install() {
            actions.push(MenuAction::Command {
                id: INSTALL_STRATA.into(),
                title: install_strata_title().into(),
                enabled: true,
                checked: false,
                alt: None,
            });
        }
        if self.offers_nexus_install() {
            actions.push(MenuAction::Command {
                id: INSTALL_NEXUS.into(),
                title: install_nexus_title().into(),
                enabled: true,
                checked: false,
                alt: None,
            });
        }
        if self.offers_pioneer_install() {
            actions.push(MenuAction::Command {
                id: INSTALL_PIONEER.into(),
                title: install_pioneer_title().into(),
                enabled: true,
                checked: false,
                alt: None,
            });
        }
        if self.offers_buran_install() {
            actions.push(MenuAction::Command {
                id: INSTALL_BURAN.into(),
                title: install_buran_title().into(),
                enabled: true,
                checked: false,
                alt: None,
            });
        }
        if self.offers_mission_install() {
            actions.push(MenuAction::Command {
                id: INSTALL_MISSION.into(),
                title: install_mission_title().into(),
                enabled: true,
                checked: false,
                alt: None,
            });
        }
        if self.offers_horizon_install() {
            actions.push(MenuAction::Command {
                id: INSTALL_HORIZON.into(),
                title: install_horizon_title().into(),
                enabled: true,
                checked: false,
                alt: None,
            });
        }
        if self.offers_cassini_install() {
            actions.push(MenuAction::Command {
                id: INSTALL_CASSINI.into(),
                title: install_cassini_title().into(),
                enabled: true,
                checked: false,
                alt: None,
            });
        }
        actions.push(MenuAction::Command {
            id: MANAGE.into(),
            title: tr("Manage Modules", "Управление модулями").into(),
            enabled: true,
            checked: false,
            alt: None,
        });
        let left = self.arrangement().side_bar == Position::Left;
        self.show_context_menu_actions(actions, &Default::default(), anchor, vec![], window, cx);
        if let Some(menu) = &mut self.context_menu {
            menu.module_menu = Some(Default::default());
            let level = &mut menu.levels[0];
            level.focused = Some(0);
            let x = if left {
                anchor.right() + px(11.)
            } else {
                anchor.left() - px(WIDTH + 11.)
            };
            level.origin = point(x, anchor.top() - px(16.));
        }
    }

    /// Menu action ids here are data, never passed to execute_command.
    /// Alt+Enter uses the same pin action as the button and VoiceOver.
    pub(in crate::workbench) fn run_module_menu_item(
        &mut self,
        row: usize,
        pin: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self
            .context_menu
            .as_ref()
            .filter(|m| m.module_menu.is_some())
        else {
            return;
        };
        let actions = &menu.levels[0].actions;
        let Some(MenuAction::Command { id, .. }) = actions.get(row) else {
            return;
        };
        if row + 1 == actions.len() {
            self.hide_context_menu(window, cx);
            self.open_modules(window, cx);
            return;
        }
        if id == INSTALL_ORBIT {
            self.hide_context_menu(window, cx);
            self.install_orbit(window, cx);
            return;
        }
        if id == INSTALL_RELAY {
            self.hide_context_menu(window, cx);
            self.install_relay(window, cx);
            return;
        }
        if id == INSTALL_STRATA {
            self.hide_context_menu(window, cx);
            self.install_strata(window, cx);
            return;
        }
        if id == INSTALL_NEXUS {
            self.hide_context_menu(window, cx);
            self.install_nexus(window, cx);
            return;
        }
        if id == INSTALL_PIONEER {
            self.hide_context_menu(window, cx);
            self.install_pioneer(window, cx);
            return;
        }
        if id == INSTALL_BURAN {
            self.hide_context_menu(window, cx);
            self.install_buran(window, cx);
            return;
        }
        if id == INSTALL_MISSION {
            self.hide_context_menu(window, cx);
            self.install_mission(window, cx);
            return;
        }
        if id == INSTALL_HORIZON {
            self.hide_context_menu(window, cx);
            self.install_horizon(window, cx);
            return;
        }
        if id == INSTALL_CASSINI {
            self.hide_context_menu(window, cx);
            self.install_cassini(window, cx);
            return;
        }
        let index = self
            .modules
            .installed
            .iter()
            .position(|m| m.enabled && m.manifest.id == *id);
        let Some(index) = index else {
            self.hide_context_menu(window, cx);
            return;
        };
        if !pin {
            self.hide_context_menu(window, cx);
            self.launch_rail_module(index, window, cx);
            return;
        }
        let pinned = self.toggle_module_pin(index);
        if let Some(menu) = &mut self.context_menu
            && let MenuAction::Command { checked, alt, .. } = &mut menu.levels[0].actions[row]
        {
            *checked = pinned;
            *alt = Some(("jde.modules.pin".into(), pin_label(pinned).into()));
        }
        let status = if pinned {
            tr("Pinned", "Закреплено")
        } else {
            tr("Unpinned", "Откреплено")
        };
        self.aria_status(&format!(
            "{} · {status}",
            label(&self.modules.installed[index])
        ));
        cx.notify();
    }

    pub(in crate::workbench) fn module_menu_panel(
        &self,
        menu: &ContextMenu,
        scroll: &UniformListScrollHandle,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let root = &menu.levels[0];
        let count = root.actions.len() - 1;
        let viewport = window.viewport_size();
        let width = px(WIDTH).min(viewport.width);
        let list_height =
            px(ROW * count.min(10) as f32).min((viewport.height - px(CHROME)).max(px(0.)));
        let x = root.origin.x.min(viewport.width - width).max(px(0.));
        let y = root
            .origin
            .y
            .min(viewport.height - px(CHROME) - list_height)
            .max(px(0.));
        let manage = self.module_menu_button(
            menu.shown,
            count,
            false,
            self.icon(
                "settings",
                28.,
                17.,
                self.foreground_or("descriptionForeground"),
            )
            .id("module-settings")
            .role(Role::Button)
            .aria_label(tr("Manage Modules", "Управление модулями"))
            .rounded(px(8.))
            .hover(|style| style.bg(self.color("toolbar.hoverBackground"))),
            cx,
        );
        let header = div()
            .flex_none()
            .h(px(HEADER))
            .pb(px(7.))
            .pl(px(10.))
            .pr(px(5.))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .font_family("JDE Halo Display")
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.))
                    .child(title()),
            )
            .child(manage);
        let panel = div()
            .id("jde-module-menu")
            .debug_selector(|| "jde-module-menu".into())
            .role(Role::Menu)
            .aria_label(title())
            .absolute()
            .top(y)
            .left(x)
            .w(width)
            .occlude()
            .p(px(10.))
            .flex()
            .flex_col()
            .font_family("JDE Halo Sans")
            .text_size(px(14.))
            .bg(self.color("menu.background"))
            .text_color(self.foreground_or("menu.foreground"))
            .child(header)
            .when(count > 0, |panel| {
                let list = uniform_list(
                    "jde-module-rows",
                    count,
                    cx.processor(move |w, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|index| w.module_menu_row(index, cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(scroll)
                .w_full()
                .h(list_height)
                .flex_none();
                panel.child(list)
            })
            .child(
                div()
                    .flex_none()
                    .m(px(7.))
                    .h(px(1.))
                    .bg(self.color("menu.separatorBackground")),
            )
            .child(self.module_menu_row(count, cx));
        floating::surface(panel, self, 14.).into_any_element()
    }

    fn module_menu_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(menu) = self.context_menu.as_ref() else {
            return div().into_any_element();
        };
        let root = &menu.levels[0];
        let Some(MenuAction::Command {
            id, title, checked, ..
        }) = root.actions.get(index)
        else {
            return div().into_any_element();
        };
        let manage = index + 1 == root.actions.len();
        let selected = root.focused == Some(index);
        let contrast = self.theme.kind.is_high_contrast();
        let color = if selected && !contrast {
            self.foreground_or("textLink.foreground")
        } else {
            self.foreground_or("menu.foreground")
        };
        let install = matches!(
            id.as_str(),
            INSTALL_ORBIT
                | INSTALL_RELAY
                | INSTALL_STRATA
                | INSTALL_NEXUS
                | INSTALL_PIONEER
                | INSTALL_BURAN
                | INSTALL_MISSION
                | INSTALL_HORIZON
                | INSTALL_CASSINI
        );
        let icon = if manage {
            self.icon("package", 18., 16., color).into_any_element()
        } else {
            self.module_icon(
                if id == INSTALL_ORBIT {
                    ORBIT
                } else if id == INSTALL_RELAY {
                    RELAY
                } else if id == INSTALL_STRATA {
                    STRATA
                } else if id == INSTALL_NEXUS {
                    NEXUS
                } else if id == INSTALL_BURAN {
                    BURAN
                } else if id == INSTALL_MISSION {
                    MISSION
                } else if id == INSTALL_HORIZON {
                    HORIZON
                } else if id == INSTALL_CASSINI {
                    CASSINI
                } else if id == INSTALL_PIONEER {
                    PIONEER
                } else if self
                    .modules
                    .installed
                    .iter()
                    .any(|m| m.manifest.id == *id && is_builtin(m))
                {
                    id
                } else {
                    ""
                },
                title,
                22.,
                color,
            )
        };
        let item = div()
            .id(("module-action", index))
            .role(Role::MenuItem)
            .debug_selector(move || format!("module-action-{index}"))
            .aria_label(title.clone())
            .when(selected, |row| row.aria_active_descendant())
            .pl(px(10.))
            .pr(px(6.))
            .h_full()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon)
            .child(div().min_w_0().truncate().child(title.clone()));
        let mut row = div()
            .id(("module-row", index))
            .w_full()
            .flex_none()
            .h(px(ROW))
            .flex()
            .items_center()
            .rounded(px(11.))
            .text_color(color)
            .when(selected && !contrast, |row| {
                row.bg(self.color("quickInputList.focusBackground"))
            })
            .when(selected && (contrast || menu.keyboard_navigation), |row| {
                row.border_1().border_color(self.color("focusBorder"))
            })
            .on_mouse_move(cx.listener(move |w, _, window, cx| {
                if w.context_menu.as_ref().is_some_and(|menu| {
                    menu.module_menu.is_some()
                        && (menu.levels[0].focused != Some(index) || menu.keyboard_navigation)
                }) {
                    w.context_menu_hover(0, Some(index), window, cx);
                }
            }))
            .child(self.module_menu_button(menu.shown, index, false, item, cx));
        if !manage && !install {
            let name = format!("{} · {}", pin_label(*checked), title);
            let pin = self
                .icon(if *checked { "pinned" } else { "pin" }, 32., 16., color)
                .id(("module-pin", index))
                .debug_selector(move || format!("module-pin-{index}"))
                .role(Role::Button)
                .aria_label(name.clone())
                .aria_keyshortcuts("Alt+Enter")
                .aria_toggled(if *checked {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .mr(px(2.))
                .rounded(px(9.))
                .hover(|style| style.bg(self.color("toolbar.hoverBackground")))
                .child(self.hover_target(
                    ("module-pin-tip", index),
                    HoverContent::Text(format!("{name}  ⌥↩")),
                    HoverOptions::instant(),
                ));
            row = row.child(self.module_menu_button(menu.shown, index, true, pin, cx));
        }
        row.into_any_element()
    }

    fn module_menu_button(
        &self,
        shown: usize,
        row: usize,
        pin: bool,
        button: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let activate =
            move |w: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>| {
                if w.context_menu.as_ref().is_some_and(|m| m.shown == shown) {
                    w.run_module_menu_item(row, pin, window, cx);
                }
            };
        let entity = cx.entity().downgrade();
        button
            .cursor_pointer()
            .active(|style| style.opacity(0.72))
            .on_click(cx.listener(move |w, _, window, cx| activate(w, window, cx)))
            .on_a11y_action(Action::Click, move |_, window, cx| {
                let _ = entity.update(cx, |w, cx| activate(w, window, cx));
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::{
        jde_modules::tests::sample,
        part_grid::tests::{open, stores},
    };
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    fn click(name: &'static str, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let bounds = cx
            .debug_bounds(name)
            .unwrap_or_else(|| panic!("missing {name}"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    }

    fn quick_menu(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let point = cx.debug_bounds(BUTTON).unwrap().center();
        cx.simulate_mouse_down(point, gpui::MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(point, gpui::MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn panorama_is_a_single_private_editor_separate_from_module_sessions(app: &mut TestAppContext) {
        let (w, cx) = open(None, &stores(), app);
        w.update(cx, |w, _| set_profile(w, "panorama"));
        click(BUTTON, cx);
        let handle = w.read_with(cx, |w, _| {
            assert!(w.panorama_active());
            assert!(!w.module_menu_open());
            let handle = w.modules.panorama.handle.clone().unwrap();
            let panel = w
                .webview_panels
                .panels
                .iter()
                .find(|p| p.handle == handle)
                .unwrap();
            assert!(panel.html.contains("Content-Security-Policy"));
            assert!(panel.html.contains("connect-src 'none'"));
            assert!(!panel.html.contains("JDE_NONCE"));
            assert!(!panel.html.contains("fakePointer"));
            handle
        });
        w.update_in(cx, |w, window, cx| {
            assert!(w.post_module_panel(serde_json::json!({})).is_err());
            window.focus(&w.action_bar_focus("activity", BUTTON, cx), cx);
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        w.update_in(cx, |w, window, cx| {
            assert_eq!(w.modules.panorama.handle.as_ref(), Some(&handle));
            let panels = &w.webview_panels.panels;
            assert_eq!(
                panels
                    .iter()
                    .filter(|p| p.view_type == "jde.panorama")
                    .count(),
                1
            );
            let message =
                |v: serde_json::Value| serde_json::json!({"message": v.to_string(), "buffers": []});
            let ready = message(serde_json::json!({"action": "ready"}));
            w.receive_module_panel_message(&handle, &ready, window, cx);
            let settings = |revision: u64| {
                message(
                    serde_json::json!({"action": "settings", "inventory": revision.to_string()}),
                )
            };
            let stale = settings(w.modules.inventory);
            w.replace_modules(vec![sample()], window, cx);
            w.receive_module_panel_message(&handle, &stale, window, cx);
            assert!(w.modules.running.is_none());
            assert!(w.quick_inputs.current().is_none());
            let current = settings(w.modules.inventory);
            w.receive_module_panel_message(&handle, &current, window, cx);
        });
        cx.run_until_parked();
        w.update_in(cx, |w, window, cx| {
            let picker = w.quick_inputs.current().unwrap();
            w.hide_quick_input_by_id(picker.id, window, cx);
            w.clear_module_profile(window, cx);
            assert!(w.modules.panorama.handle.is_none());
            assert!(!w.webview_panels.panels.iter().any(|p| p.handle == handle));
        });
    }

    fn set_profile(w: &mut Workbench, id: &str) {
        let home = std::env::temp_dir().join(format!("jde-rail-{id}-{}", std::process::id()));
        w.user_data_profiles.state = Some(crate::user_data_profile::ProfileState {
            current: storage::profiles::to_profile(id, id, &home, &home, &Default::default(), None),
            workspace: None,
        });
    }

    #[gpui::test]
    fn relay_and_orbit_share_one_menu_and_keep_their_own_pins(app: &mut TestAppContext) {
        let (w, cx) = open(None, &stores(), app);
        w.update_in(cx, |w, window, cx| {
            set_profile(w, "builtins");
            w.show_module_menu(window, cx);
            let actions = &w.context_menu.as_ref().unwrap().levels[0].actions;
            let installs = [INSTALL_ORBIT, INSTALL_RELAY, INSTALL_STRATA, INSTALL_NEXUS, INSTALL_PIONEER, INSTALL_BURAN, INSTALL_MISSION, INSTALL_HORIZON, INSTALL_CASSINI];
            for id in installs {
                assert_eq!(actions.iter().any(|action| matches!(action, MenuAction::Command {id: candidate, ..} if candidate == id)), orbit_key().is_some());
            }
            assert!(w.modules.running.is_none());
            w.replace_modules(vec![super::super::tests::orbit(), super::super::tests::relay()], window, cx);
            assert!(w.modules.pinned.is_empty());
            w.show_module_menu(window, cx);
            let actions = &w.context_menu.as_ref().unwrap().levels[0].actions;
            assert!(matches!(&actions[0], MenuAction::Command {id, title, ..} if id == ORBIT && title == "Voyager · API"));
            assert!(matches!(&actions[1], MenuAction::Command {id, title, ..} if id == RELAY && title == "Apollo · Git"));
            // Installing a built-in replaces its catalog row. The last row
            // always opens the manager, including in a build without a key.
            let expected = if orbit_key().is_some() { installs.len() } else { 2 };
            assert_eq!(actions.len(), expected + 1);
            w.run_module_menu_item(1, true, window, cx);
            assert_eq!(w.modules.pinned, [1]);
            assert!(w.modules.running.is_none(), "Pinning never runs module code");
            assert!(!w.offers_relay_install());
            assert!(!w.offers_orbit_install());
            w.clear_module_profile(window, cx);
        });
    }

    #[gpui::test]
    fn pioneer_has_one_builtin_menu_entry_and_an_independent_pin(app: &mut TestAppContext) {
        let (w, cx) = open(None, &stores(), app);
        w.update_in(cx, |w, window, cx| {
            set_profile(w, "pioneer");
            w.replace_modules(
                vec![super::super::tests::pioneer(), super::super::tests::nexus()],
                window,
                cx,
            );
            w.show_module_menu(window, cx);
            let actions = &w.context_menu.as_ref().unwrap().levels[0].actions;
            assert!(matches!(&actions[0], MenuAction::Command {id, title, ..} if id == PIONEER && title == "Pioneer · SSH / SFTP"));
            assert!(!w.offers_pioneer_install());
            assert!(!actions.iter().any(|action| matches!(action, MenuAction::Command {id,..} if id == INSTALL_PIONEER)));
            w.run_module_menu_item(0, true, window, cx);
            assert_eq!(w.modules.pinned, [0]);
            assert!(w.modules.running.is_none());
            w.clear_module_profile(window, cx);
        });
    }

    #[gpui::test]
    fn buran_has_one_builtin_menu_entry_and_an_independent_pin(app: &mut TestAppContext) {
        let (w, cx) = open(None, &stores(), app);
        w.update_in(cx, |w, window, cx| {
            set_profile(w, "buran");
            w.replace_modules(
                vec![super::super::tests::buran(), super::super::tests::pioneer()],
                window,
                cx,
            );
            w.show_module_menu(window, cx);
            let actions = &w.context_menu.as_ref().unwrap().levels[0].actions;
            assert!(matches!(&actions[0], MenuAction::Command {id, title, ..} if id == BURAN && title == "Buran · Docker"));
            assert!(!w.offers_buran_install());
            assert!(!actions.iter().any(|action| matches!(action, MenuAction::Command {id,..} if id == INSTALL_BURAN)));
            w.run_module_menu_item(0, true, window, cx);
            assert_eq!(w.modules.pinned, [0]);
            assert!(w.modules.running.is_none());
            w.clear_module_profile(window, cx);
        });
    }

    #[gpui::test]
    fn mission_has_one_builtin_menu_entry_and_an_independent_pin(app: &mut TestAppContext) {
        let (w, cx) = open(None, &stores(), app);
        w.update_in(cx, |w, window, cx| {
            set_profile(w, "mission");
            w.replace_modules(
                vec![super::super::tests::mission(), super::super::tests::pioneer()],
                window,
                cx,
            );
            w.show_module_menu(window, cx);
            let actions = &w.context_menu.as_ref().unwrap().levels[0].actions;
            assert!(matches!(&actions[0], MenuAction::Command {id, title, ..} if id == MISSION && title == tr("Mission · Tasks", "Mission · Задачи")));
            assert!(!w.offers_mission_install());
            assert!(!actions.iter().any(|action| matches!(action, MenuAction::Command {id,..} if id == INSTALL_MISSION)));
            w.run_module_menu_item(0, true, window, cx);
            assert_eq!(w.modules.pinned, [0]);
            assert!(w.modules.running.is_none());
            w.clear_module_profile(window, cx);
        });
    }

    #[gpui::test]
    fn horizon_has_one_builtin_menu_entry_and_an_independent_pin(app: &mut TestAppContext) {
        let (w, cx) = open(None, &stores(), app);
        w.update_in(cx, |w, window, cx| {
            set_profile(w, "horizon");
            w.replace_modules(
                vec![super::super::tests::horizon(), super::super::tests::pioneer()],
                window,
                cx,
            );
            w.show_module_menu(window, cx);
            let actions = &w.context_menu.as_ref().unwrap().levels[0].actions;
            assert!(matches!(&actions[0], MenuAction::Command {id, title, ..} if id == HORIZON && title == tr("Horizon · Browser", "Horizon · Браузер")));
            assert!(!w.offers_horizon_install());
            assert!(!actions.iter().any(|action| matches!(action, MenuAction::Command {id,..} if id == INSTALL_HORIZON)));
            w.run_module_menu_item(0, true, window, cx);
            assert_eq!(w.modules.pinned, [0]);
            assert!(w.modules.running.is_none());
            w.clear_module_profile(window, cx);
        });
    }

    #[gpui::test]
    fn cassini_has_one_builtin_menu_entry_and_an_independent_pin(app: &mut TestAppContext) {
        let (w, cx) = open(None, &stores(), app);
        w.update_in(cx, |w, window, cx| {
            set_profile(w, "cassini");
            w.replace_modules(
                vec![super::super::tests::cassini(), super::super::tests::pioneer()],
                window,
                cx,
            );
            w.show_module_menu(window, cx);
            let actions = &w.context_menu.as_ref().unwrap().levels[0].actions;
            assert!(matches!(&actions[0], MenuAction::Command {id, title, ..} if id == CASSINI && title == tr("Cassini · Documents", "Cassini · Документы")));
            assert!(!w.offers_cassini_install());
            assert!(!actions.iter().any(|action| matches!(action, MenuAction::Command {id,..} if id == INSTALL_CASSINI)));
            w.run_module_menu_item(0, true, window, cx);
            assert_eq!(w.modules.pinned, [0]);
            assert!(w.modules.running.is_none());
            w.clear_module_profile(window, cx);
        });
    }

    #[gpui::test]
    fn nexus_has_one_builtin_menu_entry_and_an_independent_pin(app: &mut TestAppContext) {
        let (w, cx) = open(None, &stores(), app);
        w.update_in(cx, |w, window, cx| {
            set_profile(w, "nexus");
            w.replace_modules(
                vec![super::super::tests::nexus(), super::super::tests::strata()],
                window,
                cx,
            );
            w.show_module_menu(window, cx);
            let actions = &w.context_menu.as_ref().unwrap().levels[0].actions;
            assert!(matches!(&actions[0], MenuAction::Command {id, title, ..} if id == NEXUS && title == "Hubble · NoSQL"));
            assert!(!w.offers_nexus_install());
            assert!(!actions.iter().any(|action| matches!(action, MenuAction::Command {id,..} if id == INSTALL_NEXUS)));
            w.run_module_menu_item(0, true, window, cx);
            assert_eq!(w.modules.pinned, [0]);
            assert!(w.modules.running.is_none());
            w.clear_module_profile(window, cx);
        });
    }

    #[gpui::test]
    fn module_buttons_keep_keyboard_focus_without_moving_the_drop_line(app: &mut TestAppContext) {
        let stores = stores();
        let (w, cx) = open(None, &stores, app);
        w.update_in(cx, |w, window, cx| {
            set_profile(w, "drop");
            w.replace_modules(vec![sample()], window, cx);
        });
        quick_menu(cx);
        let end = w.read_with(cx, |w, _| {
            w.drawn_action_bar_end("activity", false).unwrap()
        });
        assert_ne!(end, BUTTON);
        click("module-pin-0", cx);
        let button = cx.debug_bounds(BUTTON).unwrap();
        w.read_with(cx, |w, cx| {
            assert_eq!(
                w.drawn_action_bar_end("activity", false).as_deref(),
                Some(end.as_str())
            );
            assert!(w.drawn_action_bar_extent("activity").unwrap().bottom() <= button.top());
            let items = w.drawn_action_bar_items("activity");
            for key in [BUTTON, "jde-module-sample.test"] {
                assert!(items.contains(&w.action_bar_focus("activity", key, cx)));
            }
        });
    }

    #[gpui::test]
    fn pins_are_scoped_to_profile_and_publisher_even_with_shared_storage(app: &mut TestAppContext) {
        let stores = stores();
        let (w, cx) = open(None, &stores, app);
        w.update_in(cx, |w, window, cx| {
            set_profile(w, "desk");
            w.replace_modules(vec![sample()], window, cx);
        });
        quick_menu(cx);
        let menu = cx.debug_bounds("jde-module-menu").unwrap();
        assert!(menu.left() >= cx.debug_bounds(BUTTON).unwrap().right());
        assert_eq!(menu.size.width, px(WIDTH));
        click("module-pin-0", cx);
        assert!(cx.debug_bounds("jde-module-sample.test").is_some());
        w.read_with(cx, |w, _| {
            assert!(w.module_menu_open());
            assert!(w.modules.running.is_none());
            assert_eq!(w.modules.pinned, [0]);
        });
        w.update_in(cx, |w, window, cx| {
            w.clear_module_profile(window, cx);
            assert!(!w.module_menu_open());
            set_profile(w, "review");
            w.replace_modules(vec![sample()], window, cx);
            assert!(w.modules.pinned.is_empty());
            w.clear_module_profile(window, cx);
            set_profile(w, "desk");
            let mut other = sample();
            other.public_key = "fb".repeat(32);
            w.replace_modules(vec![other], window, cx);
            assert!(w.modules.pinned.is_empty());
            w.replace_modules(vec![sample()], window, cx);
            assert_eq!(w.modules.pinned, [0]);
            w.replace_modules(
                vec![Installed {
                    enabled: false,
                    ..sample()
                }],
                window,
                cx,
            );
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("jde-module-sample.test").is_none());
        quick_menu(cx);
        assert!(cx.debug_bounds("module-pin-0").is_none());
        w.read_with(cx, |w, _| {
            let actions = &w.context_menu.as_ref().unwrap().levels[0].actions;
            assert!(matches!(actions.last(), Some(MenuAction::Command {id, ..}) if id == MANAGE));
            assert!(!actions.iter().any(
                |action| matches!(action, MenuAction::Command {id, ..} if id == "sample.test")
            ));
        });
        cx.simulate_keystrokes("escape");
        w.update_in(cx, |w, window, cx| {
            w.replace_modules(vec![sample()], window, cx)
        });
        quick_menu(cx);
        cx.simulate_keystrokes("home alt-enter escape");
        assert!(cx.debug_bounds("jde-module-sample.test").is_none());
        assert!(
            stores
                .profile
                .lock()
                .unwrap()
                .get("jde.modules.pinned.desk")
                .is_none()
        );
    }

    #[gpui::test]
    fn menu_and_pinned_button_choose_among_commands_without_starting_one(app: &mut TestAppContext) {
        let _russian = crate::nls::test_pack::russian();
        let (w, cx) = open(None, &stores(), app);
        w.update_in(cx, |w, window, cx| {
            let mut package = sample();
            let mut second = package.manifest.commands[0].clone();
            second.id = "other".into();
            second.shortcut = None;
            package.manifest.commands.push(second);
            w.replace_modules(vec![package], window, cx);
            window.focus(&w.action_bar_focus("activity", BUTTON, cx), cx);
        });
        cx.run_until_parked();
        quick_menu(cx);
        w.read_with(cx, |w, _| {
            let actions = &w.context_menu.as_ref().unwrap().levels[0].actions;
            assert!(matches!(&actions[0], MenuAction::Command {title, ..} if title == "Пример"));
            assert!(matches!(actions.last(), Some(MenuAction::Command {title, ..}) if title == "Управление модулями"));
        });
        cx.simulate_keystrokes("home alt-enter escape");
        w.update_in(cx, |w, window, cx| {
            assert!(
                w.action_bar_focus("activity", BUTTON, cx)
                    .is_focused(window)
            );
            assert_eq!(w.modules.pinned, [0]);
        });
        click("jde-module-sample.test", cx);
        w.update_in(cx, |w, window, cx| {
            let picker = w.quick_inputs.current().unwrap();
            assert!(picker.title.as_deref().unwrap().contains("Пример"));
            assert!(w.modules.running.is_none());
            w.hide_quick_input_by_id(picker.id, window, cx);
        });
        quick_menu(cx);
        click("module-action-0", cx);
        w.read_with(cx, |w, _| {
            assert!(w.quick_inputs.current().is_some());
            assert!(!w.module_menu_open());
            assert!(w.modules.running.is_none());
        });
    }

    #[gpui::test]
    fn empty_menu_opens_the_profile_manager_and_long_menus_reveal_the_focused_row(
        app: &mut TestAppContext,
    ) {
        let (w, cx) = open(None, &stores(), app);
        w.update(cx, |w, _| set_profile(w, "rail-empty"));
        quick_menu(cx);
        cx.simulate_keystrokes("end enter");
        w.update_in(cx, |w, window, cx| {
            let picker = w.quick_inputs.current().unwrap();
            assert!(picker.title.as_deref().unwrap().contains("rail-empty"));
            w.hide_quick_input_by_id(picker.id, window, cx);
            let packages = (0..30)
                .map(|i| {
                    let mut package = sample();
                    package.manifest.id = format!("sample.item{i}");
                    package
                })
                .collect();
            w.replace_modules(packages, window, cx);
        });
        quick_menu(cx);
        cx.simulate_keystrokes("end up");
        let panel = cx.debug_bounds("jde-module-menu").unwrap();
        let row = cx.debug_bounds("module-action-29").unwrap();
        assert!(panel.top() <= row.top() && row.bottom() <= panel.bottom());
        cx.simulate_keystrokes("escape");
        assert!(w.read_with(cx, |w, _| !w.module_menu_open()));
    }
}
