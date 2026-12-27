//! Invocation-local broker jobs. The interactive protocol remains sequential, while
//! slow Git, Docker and HTTPS work runs on one owned worker with its own cancellation flag.

use crate::{Permission, Result, broker};
use jde_module_sdk::{Request, valid_id};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

// Every broker subprocess observes cancellation and kills its process group. A
// bounded join also protects teardown from a stuck filesystem or OS operation.
const TEARDOWN_WAIT: Duration = Duration::from_secs(1);

#[derive(Clone)]
struct Scope {
    root: PathBuf,
    module: String,
    permissions: Vec<Permission>,
    project: Option<PathBuf>,
    trusted: bool,
}

impl Scope {
    fn authorize(&self, request: &Request) -> Result<()> {
        if !self.trusted || self.project.is_none() {
            return Err("untrusted_project".into());
        }
        let allows = |permission| self.permissions.contains(&permission);
        let permitted = match request {
            Request::Containers { operation, args }
                if valid_id(operation) && args.is_object() && !operation.starts_with("shell_") =>
            {
                allows(Permission::Containers)
            }
            Request::Git { operation, args } if valid_id(operation) && args.is_object() => {
                allows(Permission::Git)
            }
            Request::ConnectedGit {
                connection,
                operation,
                args,
                ..
            } if valid_id(connection) && valid_id(operation) && args.is_object() => {
                allows(Permission::Git)
                    && allows(Permission::Network)
                    && allows(Permission::Connections)
            }
            Request::Http { connection, .. } => {
                allows(Permission::Network)
                    && (connection.is_none() || allows(Permission::Connections))
            }
            Request::ConnectedHttp { .. } => {
                allows(Permission::Network) && allows(Permission::Connections)
            }
            // In particular, jobs cannot nest or borrow prompt, storage, arbitrary
            // tool, inter-module, clipboard or webview capabilities.
            _ => return Err("invalid_job_request".into()),
        };
        if !permitted {
            return Err("permission_denied".into());
        }
        Ok(())
    }

    fn run(&self, request: Request, cancel: &AtomicBool) -> Result<Value> {
        broker::handle(
            &self.root,
            &self.module,
            &self.permissions,
            self.project.as_deref(),
            self.trusted,
            request,
            cancel,
        )
    }
}

struct Job {
    id: u64,
    cancel: Arc<AtomicBool>,
    reply: Receiver<Value>,
    result: Option<Value>,
    worker: Option<JoinHandle<()>>,
}

impl Job {
    fn refresh(&mut self) {
        if self.result.is_none() {
            self.result = match self.reply.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Disconnected) => {
                    Some(json!({"state":"done","error":"job_failed"}))
                }
                Err(TryRecvError::Empty) => None,
            };
        }
        // A send precedes the final return of the worker; never join merely because
        // its result arrived, since this path also services UI input and polling.
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(worker) = self.worker.take()
        {
            let _ = worker.join();
        }
    }

    fn response(&mut self) -> Value {
        self.refresh();
        self.result
            .clone()
            .unwrap_or_else(|| json!({"state":"running"}))
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        if self.result.is_none() {
            self.result = self.reply.recv_timeout(TEARDOWN_WAIT).ok();
        }
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(worker) = self.worker.take()
        {
            let _ = worker.join();
        }
        // If an OS call has not returned, dropping JoinHandle detaches the already
        // cancelled worker. It owns every input and cannot access Session or UI
        // state. Normal broker subprocesses exit before the deadline. The host
        // must never wait forever when the OS itself stops servicing an I/O call.
    }
}

/// A registry belongs to exactly one `exchange`, with no process-global job IDs
/// or stored credentials. Teardown always cancels the invocation's worker.
pub(super) struct GitJobs {
    scope: Scope,
    next: u64,
    active: Option<Job>,
}

impl GitJobs {
    pub(super) fn new(
        root: &Path,
        module: &str,
        permissions: &[Permission],
        project: Option<&Path>,
        trusted: bool,
    ) -> Self {
        Self {
            scope: Scope {
                root: root.into(),
                module: module.into(),
                permissions: permissions.to_vec(),
                project: project.map(Path::to_path_buf),
                trusted,
            },
            next: 1,
            active: None,
        }
    }

    pub(super) fn start(&mut self, request: Request) -> Result<Value> {
        self.start_with(request, |scope, request, cancel| scope.run(request, cancel))
    }

    fn start_with(
        &mut self,
        request: Request,
        perform: impl FnOnce(Scope, Request, &AtomicBool) -> Result<Value> + Send + 'static,
    ) -> Result<Value> {
        self.scope.authorize(&request)?;
        if self.running() {
            return Err("operation_in_progress".into());
        }
        let id = self.next;
        let next = id.checked_add(1).ok_or("limit_exceeded")?;
        let scope = self.scope.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (sender, reply) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("jde-module-job".into())
            .spawn(move || {
                let result = perform(scope, request, &stop);
                let response = match result {
                    Ok(value) => json!({"state":"done","result":value}),
                    Err(error) => json!({"state":"done","error":error}),
                };
                // Reserve the largest possible request ID. Keep only the bounded
                // completed response, so polling never reserializes or retains an
                // oversized result/error returned by an otherwise valid broker.
                let response = match super::bounded_reply(u64::MAX, Ok(response)) {
                    jde_module_sdk::HostFrame::Reply {
                        result: Ok(value), ..
                    } => value,
                    _ => json!({"state":"done","error":"limit_exceeded"}),
                };
                let _ = sender.send(response);
            })
            .map_err(|_| "job_unavailable")?;
        self.active = Some(Job {
            id,
            cancel,
            reply,
            result: None,
            worker: Some(worker),
        });
        self.next = next;
        Ok(json!({"job":id}))
    }

    pub(super) fn running(&mut self) -> bool {
        if let Some(job) = &mut self.active {
            job.refresh();
            return job.result.is_none();
        }
        false
    }

    fn job(&mut self, id: u64) -> Result<&mut Job> {
        self.active
            .as_mut()
            .filter(|job| job.id == id)
            .ok_or_else(|| "unknown_job".into())
    }

    pub(super) fn poll(&mut self, id: u64) -> Result<Value> {
        Ok(self.job(id)?.response())
    }

    pub(super) fn cancel(&mut self, id: u64) -> Result<Value> {
        let job = self.job(id)?;
        job.refresh();
        if job.result.is_none() {
            job.cancel.store(true, Ordering::Release);
        }
        Ok(job.response())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn scope(permissions: &[Permission], trusted: bool) -> GitJobs {
        GitJobs::new(
            Path::new("/tmp"),
            "sample.relay",
            permissions,
            Some(Path::new("/tmp")),
            trusted,
        )
    }

    fn status() -> Request {
        Request::Git {
            operation: "status".into(),
            args: json!({}),
        }
    }

    fn done(jobs: &mut GitJobs, id: u64) -> Value {
        let started = Instant::now();
        loop {
            let result = jobs.poll(id).unwrap();
            if result["state"] == "done" {
                return result;
            }
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "job did not finish"
            );
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn one_worker_keeps_polling_nonblocking_and_retains_completed_result() {
        let mut jobs = scope(&[Permission::Git], true);
        let (release, wait) = mpsc::channel();
        assert_eq!(
            jobs.start_with(status(), move |_, _, _| {
                wait.recv_timeout(Duration::from_secs(2)).unwrap();
                Ok(json!({"branch":"main"}))
            })
            .unwrap(),
            json!({"job":1})
        );
        assert_eq!(jobs.poll(1).unwrap(), json!({"state":"running"}));
        assert_eq!(jobs.start(status()).unwrap_err(), "operation_in_progress");
        assert_eq!(jobs.poll(0).unwrap_err(), "unknown_job");
        release.send(()).unwrap();
        let completed = done(&mut jobs, 1);
        assert_eq!(
            completed,
            json!({"state":"done","result":{"branch":"main"}})
        );
        assert_eq!(jobs.poll(1).unwrap(), completed);
        assert_eq!(jobs.cancel(1).unwrap(), completed);
        assert_eq!(
            jobs.start_with(status(), |_, _, _| Ok(Value::Null))
                .unwrap(),
            json!({"job":2})
        );
        assert_eq!(jobs.poll(1).unwrap_err(), "unknown_job");
        assert_eq!(done(&mut jobs, 2), json!({"state":"done","result":null}));
    }

    #[test]
    fn interactive_pages_complete_more_than_512_jobs_without_a_lifetime_quota() {
        use super::super::InteractiveBudget;
        use std::sync::atomic::AtomicUsize;

        let now = Instant::now();
        let mut budget = InteractiveBudget::new(now);
        let mut remaining = 512;
        budget
            .admit(
                &mut remaining,
                &Request::OpenView {
                    html: "<!--CSP-->".into(),
                },
                false,
                now,
            )
            .unwrap();
        let mut jobs = scope(&[Permission::Git], true);
        let workers = Arc::new(AtomicUsize::new(0));
        for id in 1..=768u64 {
            // Advance the same monotonic clock used by the production gate rather
            // than making the regression test wait through real rate windows.
            let instant = now + Duration::from_secs(id);
            budget
                .admit(
                    &mut remaining,
                    &Request::StartJob {
                        request: Box::new(status()),
                    },
                    true,
                    instant,
                )
                .unwrap();
            let active = workers.clone();
            assert_eq!(
                jobs.start_with(status(), move |_, _, _| {
                    assert_eq!(active.fetch_add(1, Ordering::SeqCst), 0);
                    active.fetch_sub(1, Ordering::SeqCst);
                    Ok(json!({"selection":id}))
                })
                .unwrap(),
                json!({"job":id})
            );
            budget
                .admit(&mut remaining, &Request::PollJob { job: id }, true, instant)
                .unwrap();
            assert_eq!(done(&mut jobs, id)["result"], json!({"selection":id}));
        }
        assert_eq!(remaining, 511);
        assert_eq!(workers.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn oversized_completed_results_are_replaced_once_and_do_not_poison_later_jobs() {
        let mut jobs = scope(&[Permission::Git], true);
        for (index, result) in [
            Ok(json!({"patch":"\0".repeat(jde_module_sdk::MAX_FRAME / 6)})),
            Err("x".repeat(jde_module_sdk::MAX_FRAME)),
        ]
        .into_iter()
        .enumerate()
        {
            let id = index as u64 + 1;
            jobs.start_with(status(), move |_, _, _| result).unwrap();
            let expected = json!({"state":"done","error":"limit_exceeded"});
            assert_eq!(done(&mut jobs, id), expected);
            assert_eq!(jobs.poll(id).unwrap(), expected);
            assert_eq!(jobs.cancel(id).unwrap(), expected);
            let retained = jobs.active.as_ref().unwrap().result.as_ref().unwrap();
            assert!(serde_json::to_vec(retained).unwrap().len() < 128);
        }
        jobs.start_with(status(), |_, _, _| Ok(json!({"ok":true})))
            .unwrap();
        assert_eq!(done(&mut jobs, 3)["result"], json!({"ok":true}));
    }

    #[test]
    fn jobs_recheck_trust_and_payload_permissions_before_spawning() {
        let mut untrusted = scope(&[Permission::Git, Permission::Network], false);
        assert_eq!(untrusted.start(status()).unwrap_err(), "untrusted_project");
        let mut no_root = GitJobs::new(
            Path::new("/tmp"),
            "sample.relay",
            &[Permission::Git],
            None,
            true,
        );
        assert_eq!(no_root.start(status()).unwrap_err(), "untrusted_project");
        let mut github_only = scope(&[Permission::Network], true);
        assert_eq!(
            github_only.start(status()).unwrap_err(),
            "permission_denied"
        );
        let request = Request::Http {
            url: "https://example.com".into(),
            method: "GET".into(),
            body: String::new(),
            connection: Some("github".into()),
        };
        assert_eq!(github_only.start(request).unwrap_err(), "permission_denied");
        let mut git_only = scope(&[Permission::Git], true);
        let request = Request::Http {
            url: "https://example.com".into(),
            method: "GET".into(),
            body: String::new(),
            connection: None,
        };
        assert_eq!(git_only.start(request).unwrap_err(), "permission_denied");
    }

    #[test]
    fn container_jobs_require_a_separate_grant_and_do_not_own_terminals() {
        let req = |op: &str| Request::Containers {
            operation: op.into(),
            args: json!({}),
        };
        let mut no_permission = scope(
            &[Permission::Git, Permission::RunProcess, Permission::Network],
            true,
        );
        assert_eq!(
            no_permission.start(req("snapshot")).unwrap_err(),
            "permission_denied"
        );
        let mut untrusted = scope(&[Permission::Containers], false);
        assert_eq!(
            untrusted.start(req("snapshot")).unwrap_err(),
            "untrusted_project"
        );
        let mut allowed = scope(&[Permission::Containers], true);
        assert_eq!(
            allowed.start(req("shell_open")).unwrap_err(),
            "invalid_job_request"
        );
        assert_eq!(
            allowed
                .start_with(req("snapshot"), |_, _, _| Ok(json!(1)))
                .unwrap()["job"],
            1
        );
        assert_eq!(done(&mut allowed, 1)["result"], 1);
    }

    #[test]
    fn nesting_arbitrary_tools_and_invalid_operations_cannot_be_jobs() {
        let mut jobs = scope(
            &[
                Permission::Git,
                Permission::Network,
                Permission::RunProcess,
                Permission::Interactive,
            ],
            true,
        );
        for request in [
            Request::StartJob {
                request: Box::new(status()),
            },
            Request::Run {
                program: "git".into(),
                args: vec![],
            },
            Request::Write {
                path: "x".into(),
                text: "x".into(),
                expected: None,
            },
            Request::Git {
                operation: "_start".into(),
                args: json!({}),
            },
            Request::Git {
                operation: "status".into(),
                args: Value::Null,
            },
        ] {
            assert_eq!(jobs.start(request).unwrap_err(), "invalid_job_request");
        }
        assert!(jobs.active.is_none());
    }

    #[test]
    fn cancelling_a_job_preserves_success_and_reports_failure_separately() {
        let mut jobs = scope(&[Permission::Git], true);
        jobs.start_with(status(), |_, _, cancel| {
            let start = Instant::now();
            while !cancel.load(Ordering::Acquire) {
                assert!(start.elapsed() < Duration::from_secs(2));
                thread::sleep(Duration::from_millis(1));
            }
            Err("cancelled".into())
        })
        .unwrap();
        let reply = jobs.cancel(1).unwrap();
        assert!(reply["state"] == "running" || reply["error"] == "cancelled");
        assert_eq!(
            done(&mut jobs, 1),
            json!({"state":"done","error":"cancelled"})
        );
        assert_eq!(jobs.cancel(99).unwrap_err(), "unknown_job");
    }

    #[test]
    fn dropping_the_invocation_signals_its_worker_and_cleans_up() {
        let mut jobs = scope(&[Permission::Git], true);
        let (exited, done) = mpsc::sync_channel(1);
        jobs.start_with(status(), move |_, _, cancel| {
            while !cancel.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(1));
            }
            exited.send(()).unwrap();
            Err("cancelled".into())
        })
        .unwrap();
        let started = Instant::now();
        drop(jobs);
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(done.recv_timeout(Duration::from_secs(1)), Ok(()));
    }

    #[test]
    fn vanished_workers_report_failure_without_hanging_the_page() {
        let mut jobs = scope(&[Permission::Git], true);
        jobs.start_with(status(), |_, _, _| panic!("synthetic worker failure"))
            .unwrap();
        assert_eq!(
            done(&mut jobs, 1),
            json!({"state":"done","error":"job_failed"})
        );
    }

    #[test]
    fn scopes_do_not_share_job_identifiers_or_results() {
        let mut one = scope(&[Permission::Git], true);
        let mut two = scope(&[Permission::Git], true);
        one.start_with(status(), |_, _, _| Ok(json!("first")))
            .unwrap();
        assert_eq!(two.poll(1).unwrap_err(), "unknown_job");
        two.start_with(status(), |_, _, _| Ok(json!("second")))
            .unwrap();
        assert_eq!(done(&mut one, 1)["result"], "first");
        assert_eq!(done(&mut two, 1)["result"], "second");
    }

    #[test]
    fn connected_https_requires_both_network_and_connections() {
        let request = || Request::ConnectedHttp {
            url: "https://example.com".into(),
            method: "GET".into(),
            body: String::new(),
            headers: Value::Null,
            connection: "github".into(),
        };
        let mut no_network = scope(&[Permission::Connections], true);
        assert_eq!(
            no_network.start(request()).unwrap_err(),
            "permission_denied"
        );
        let mut allowed = scope(&[Permission::Network, Permission::Connections], true);
        allowed
            .start_with(request(), |_, _, _| Ok(json!({"status":200,"body":"{}"})))
            .unwrap();
        assert_eq!(done(&mut allowed, 1)["result"]["status"], 200);
    }

    #[test]
    fn connected_git_requires_all_three_capabilities_and_trust_before_starting() {
        let request = || Request::ConnectedGit {
            connection: "github".into(),
            origin: "https://api.github.com".into(),
            operation: "fetch".into(),
            args: json!({"repo":"."}),
        };
        let all = [
            Permission::Git,
            Permission::Network,
            Permission::Connections,
        ];
        for missing in 0..3 {
            let permissions: Vec<_> = all
                .iter()
                .enumerate()
                .filter_map(|(index, permission)| (index != missing).then_some(*permission))
                .collect();
            let mut denied = scope(&permissions, true);
            assert_eq!(denied.start(request()).unwrap_err(), "permission_denied");
            assert!(denied.active.is_none());
        }
        let mut untrusted = scope(&all, false);
        assert_eq!(untrusted.start(request()).unwrap_err(), "untrusted_project");
        let mut allowed = scope(&all, true);
        allowed
            .start_with(request(), |_, _, _| Ok(json!({"ok":true})))
            .unwrap();
        assert_eq!(done(&mut allowed, 1)["result"], json!({"ok":true}));
    }
}
