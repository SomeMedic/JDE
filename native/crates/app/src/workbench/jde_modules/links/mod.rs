//! Interactive, first-party handoffs. Module invocations remain
//! independent. No caller-supplied command, panel handle or source identity.
mod protocol;

use super::{ModuleContext, Workbench, manager, tr};
use gpui::{Context, Window};
use manager::{BURAN, PIONEER};
use protocol::Link;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const OPEN_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct Links {
    ready: HashSet<String>,
    unsupported: HashSet<String>,
    pending: Vec<Pending>,
    docker: Option<Grant>,
}

struct Pending {
    sender: String,
    recipient: Weak<AtomicBool>,
    context: ModuleContext,
    started: Instant,
    link: Link,
    // Dropping a queued link (e.g. on close or profile change) cancels the timer.
    _expiry: gpui::Task<()>,
}

// Identifiers supplied by a panel never suffice to address a second session.
// A grant belongs to exactly these two private views, not to their module IDs.
struct Grant {
    pioneer: String,
    buran: String,
    session: String,
    last: u64,
    outstanding: Option<u64>,
}

impl Links {
    pub fn finish_launch(&mut self, cancel: &Arc<AtomicBool>) -> bool {
        self.discard(&Arc::downgrade(cancel))
    }

    fn discard(&mut self, recipient: &Weak<AtomicBool>) -> bool {
        let count = self.pending.len();
        self.pending.retain(|p| !p.recipient.ptr_eq(recipient));
        self.pending.len() != count
    }

    fn remove(
        &mut self,
        handle: &str,
        invocation: Option<&Arc<AtomicBool>>,
    ) -> Option<(String, Value)> {
        self.ready.remove(handle);
        self.unsupported.remove(handle);
        self.pending.retain(|p| p.sender != handle);
        if let Some(owner) = invocation {
            self.finish_launch(owner);
        }
        let grant = self.docker.as_ref()?;
        let (peer, source) = if grant.buran == handle {
            (&grant.pioneer, "buran")
        } else if grant.pioneer == handle {
            (&grant.buran, "pioneer")
        } else {
            return None;
        };
        let closed = (
            peer.clone(),
            json!({"kind":"jde_link","source":source,"type":"dockerClosed","data":{"session":grant.session}}),
        );
        self.docker = None;
        Some(closed)
    }
}

fn unavailable() -> String {
    tr(
        "This module is unavailable. Check its installation and version in Modules.",
        "Модуль недоступен. Проверьте установку и версию в разделе «Модули».",
    )
    .into()
}
fn stale() -> String {
    tr(
        "This link has expired. Open it again from the original tab.",
        "Ссылка устарела. Откройте её заново из исходной вкладки.",
    )
    .into()
}

impl Workbench {
    fn link_package(&self, id: &str) -> bool {
        let key = manager::orbit_key();
        (key.is_some() || cfg!(test))
            && self.modules.installed.iter().any(|m| {
                m.enabled
                    && m.manifest.id == id
                    && manager::builtin(id).is_some_and(|entry| {
                        semver::Version::parse(&m.manifest.version).is_ok_and(|version| {
                            version
                                >= semver::Version::parse(entry.links_since)
                                    .expect("built-in version")
                        })
                    })
                    && manager::can_open_builtin(&m.manifest, &m.public_key, key)
            })
    }

    pub(super) fn module_link_template(&mut self, template: &str) -> Option<String> {
        let job = self.modules.running.as_ref()?;
        if !self.link_package(job.module.as_deref()?) {
            if self.modules.links.finish_launch(&job.cancel) {
                self.notify_warning(unavailable());
            }
            return None;
        }
        let script = concat!(
            r#"<!--CSP--><script nonce="JDE_NONCE">"#,
            include_str!("bridge.js"),
            "</script>"
        );
        Some(template.replacen("<!--CSP-->", script, 1))
    }

    fn link_job(&self, id: &str) -> Option<&Arc<AtomicBool>> {
        let project = self.cassini_project();
        self.modules
            .running
            .iter()
            .chain(self.modules.sessions.iter().map(|s| &s.running))
            .find(|job| {
                job.invocation
                    && job.module.as_deref() == Some(id)
                    && job.project.as_deref() == project
                    && !job.cancel.load(Ordering::Acquire)
            })
            .map(|job| &job.cancel)
    }

    fn link_source(&self, handle: &str) -> Option<&str> {
        let view = self.modules.view_for_panel(handle)?;
        let owner = self.modules.panel_invocation(handle)?;
        if view.closed
            || !self.link_package(&view.module)
            || !Arc::ptr_eq(&owner, self.link_job(&view.module)?)
            || (self.workspace().is_some() && !self.workspace_trust.is_trusted())
        {
            return None;
        }
        Some(&view.module)
    }

    pub(super) fn module_link_closed(&mut self, handle: &str) {
        let owner = self.modules.panel_invocation(handle);
        if let Some((peer, message)) = self.modules.links.remove(handle, owner.as_ref()) {
            let _ = self.post_module_panel_to(&peer, message);
        }
    }

    pub(super) fn module_link_event(
        &mut self,
        handle: &str,
        msg: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.link_source(handle).is_none() {
            return;
        }
        let result = if msg["action"] == "jde_links_ready" {
            if self.modules.links.unsupported.contains(handle) {
                return;
            }
            if msg["version"].as_u64() == Some(1) {
                self.link_ready(handle, window, cx)
            } else {
                self.modules.links.ready.remove(handle);
                self.modules.links.unsupported.insert(handle.to_owned());
                if let Some(owner) = self.modules.panel_invocation(handle) {
                    self.modules.links.finish_launch(&owner);
                }
                Err(unavailable())
            }
        } else if self.modules.links.ready.contains(handle) {
            serde_json::from_value::<Link>(msg)
                .map_err(|_| stale())
                .and_then(|link| self.route_link(handle, link, window, cx))
        } else {
            return;
        };
        if let Err(message) = result {
            self.notify_warning(message);
            cx.notify();
        }
    }

    fn link_ready(
        &mut self,
        handle: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if !self.modules.links.ready.insert(handle.to_owned()) {
            return Ok(());
        }
        let owner = self.modules.panel_invocation(handle).ok_or_else(stale)?;
        let Some(index) = self
            .modules
            .links
            .pending
            .iter()
            .position(|p| p.recipient.ptr_eq(&Arc::downgrade(&owner)))
        else {
            return Ok(());
        };
        let p = self.modules.links.pending.swap_remove(index);
        if !p.context.matches(self) || p.started.elapsed() >= OPEN_TIMEOUT {
            return Err(stale());
        }
        self.deliver_link(&p.sender, handle, p.link, window, cx)
    }

    fn route_link(
        &mut self,
        handle: &str,
        link: Link,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let source = self.link_source(handle).ok_or_else(stale)?;
        let target = link.destination(source).ok_or_else(stale)?;
        // Pioneer can disconnect while Buran is still starting. A revoked
        // capability must never be delivered to a late ready event.
        if source == PIONEER && link.kind == "dockerClosed" {
            if let Some(index) = self.modules.links.pending.iter().position(|p| {
                p.sender == handle
                    && p.link.kind == "docker"
                    && p.link.data["session"] == link.data["session"]
            }) {
                self.modules.links.pending.swap_remove(index);
                return Ok(());
            }
        }
        if !self.link_package(target) {
            return Err(unavailable());
        }
        let reply = matches!(
            link.kind.as_str(),
            "dockerRequest" | "dockerResult" | "dockerClosed" | "branchCreated"
        );
        if !reply
            && !self.editors.active().is_some_and(|editor| {
                self.webview_panels
                    .panels
                    .iter()
                    .any(|p| p.handle == handle && p.shows(editor))
            })
        {
            return Err(stale());
        }
        if let Some(view) = self.modules.view_for_module(target) {
            let destination = view.handle.clone();
            if self.modules.links.ready.contains(&destination) {
                return self.deliver_link(handle, &destination, link, window, cx);
            }
            if self.modules.links.unsupported.contains(&destination) {
                return Err(unavailable());
            }
        }
        // Never start a new SSH session or reopen a task board for an unsolicited result.
        if reply {
            return Err(stale());
        }
        if self.link_job(target).is_none() {
            self.run_module(target, "open", json!({}), window, cx);
        }
        let owner = Arc::downgrade(self.link_job(target).ok_or_else(unavailable)?);
        if self
            .modules
            .links
            .pending
            .iter()
            .any(|p| p.recipient.ptr_eq(&owner))
        {
            return Err(tr(
                "Please wait for the module to open.",
                "Дождитесь открытия модуля.",
            )
            .into());
        }
        let context = ModuleContext::capture(self);
        let recipient = owner.clone();
        let expiry = cx.spawn(async move |workbench, cx| {
            cx.background_executor().timer(OPEN_TIMEOUT).await;
            let _ = workbench.update(cx, |w, cx| {
                if w.modules.links.discard(&recipient) {
                    w.notify_warning(stale());
                    cx.notify();
                }
            });
        });
        self.modules.links.pending.push(Pending {
            sender: handle.into(),
            recipient: owner,
            context,
            started: Instant::now(),
            link,
            _expiry: expiry,
        });
        Ok(())
    }

    fn deliver_link(
        &mut self,
        handle: &str,
        destination: &str,
        link: Link,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let source = self.link_source(handle).ok_or_else(stale)?;
        let target = self.link_source(destination).ok_or_else(stale)?;
        if link.destination(source) != Some(target) {
            return Err(stale());
        }
        let alias = manager::builtin(source).ok_or_else(stale)?.alias;
        let kind = link.kind.as_str();
        let data = &link.data;
        let background = matches!(kind, "dockerRequest" | "dockerResult" | "dockerClosed");
        if background {
            let grant = self.modules.links.docker.as_ref().ok_or_else(stale)?;
            let (pioneer, buran) = if source == PIONEER {
                (handle, destination)
            } else {
                (destination, handle)
            };
            if grant.session != data["session"].as_str().unwrap_or_default()
                || grant.pioneer != pioneer
                || grant.buran != buran
                || !matches!(target, PIONEER | BURAN)
            {
                return Err(stale());
            }
            let id = data["id"].as_u64();
            if (kind == "dockerRequest"
                && (grant.outstanding.is_some() || id.is_none_or(|n| n <= grant.last)))
                || (kind == "dockerResult" && grant.outstanding != id)
            {
                return Err(stale());
            }
        }
        let message = json!({"kind":"jde_link","source":alias,"type":kind,"data":data});
        self.post_module_panel_to(destination, message)?;
        let grant = &mut self.modules.links.docker;
        match kind {
            "docker" => {
                *grant = Some(Grant {
                    pioneer: handle.into(),
                    buran: destination.into(),
                    session: data["session"].as_str().unwrap().into(),
                    last: 0,
                    outstanding: None,
                })
            }
            "dockerClosed" => *grant = None,
            "dockerRequest" => {
                if let Some(g) = grant {
                    g.last = data["id"].as_u64().unwrap();
                    g.outstanding = Some(g.last);
                }
            }
            "dockerResult" => {
                if let Some(g) = grant {
                    g.outstanding = None;
                }
            }
            _ => {}
        }
        if !background {
            self.reveal_webview_panel(destination, &Value::Null, window, cx);
            self.select_nexus_tree(true);
        }
        cx.notify();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
