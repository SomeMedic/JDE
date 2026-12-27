//! Apollo owns review state in a separate process; Git and credentials stay in JDE's broker.
//! One asynchronous job runs at a time. Idle tabs sleep until an actual view event arrives.
#![forbid(unsafe_code)]

#[cfg(test)]
mod backend_contract;
mod git_transport;
mod github;
mod publication;
mod storage;

use jde_module_sdk::{Context, Permission, Request, Value, json, serve};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

fn template() -> String {
    include_str!("../ui/index.html")
        .replace(
            "<!--LOGO-->",
            include_str!("../../../port/preview/icons/pebble/relay.svg"),
        )
        .replace(
            "<!--STYLE-->",
            concat!("<style>", include_str!("../ui/style.css"), "</style>"),
        )
        .replace(
            "<!--MODEL-->",
            concat!(
                "<script nonce=\"JDE_NONCE\">",
                include_str!("../ui/model.js"),
                "</script>"
            ),
        )
        .replace(
            "<!--SCRIPT-->",
            concat!(
                "<script nonce=\"JDE_NONCE\">",
                include_str!("../ui/app.js"),
                "</script>"
            ),
        )
}

struct Session {
    workspace: Value,
    locale: String,
}

impl Session {
    fn new(workspace: Value, locale: &str) -> Self {
        let mut session = Self {
            workspace: storage::workspace(&workspace).unwrap_or_else(|_| storage::empty()),
            locale: locale.into(),
        };
        // Migrate the original single-repository configuration only to the
        // repository that owned it; it must not leak into newly selected repos.
        let active = session.active().to_owned();
        if session.workspace["githubRepositories"][&active].is_null()
            && session.workspace["github"]["owner"].is_string()
            && session.workspace["github"]["name"].is_string()
        {
            session.workspace["githubRepositories"][active] = session.workspace["github"].clone();
        }
        session
    }

    fn active(&self) -> &str {
        self.workspace["activeRepository"].as_str().unwrap_or(".")
    }

    fn repositories(&self) -> Value {
        json!(
            self.workspace["repositories"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|path| json!({"path":path,"name":repository_name(path)}))
                .collect::<Vec<_>>()
        )
    }

    fn github(&self) -> Value {
        self.github_for(self.active())
    }

    fn github_for(&self, repository: &str) -> Value {
        if let Some(configuration) = self.workspace["githubRepositories"].get(repository) {
            return configuration.clone();
        }
        let mut fallback = self.workspace.get("github").cloned().unwrap_or_else(
            || json!({"origin":"https://api.github.com","enterprise":false,"connection":"github"}),
        );
        if let Some(object) = fallback.as_object_mut() {
            object.remove("owner");
            object.remove("name");
            object.insert("gitAuthentication".into(), json!("system"));
        }
        fallback
    }

    fn set_github(&mut self, configuration: Value) {
        let active = self.active().to_owned();
        self.set_github_for(&active, configuration);
    }

    fn set_github_for(&mut self, repository: &str, configuration: Value) {
        self.workspace["githubRepositories"][repository] = configuration.clone();
        if repository != self.active() {
            return;
        }
        let mut account = configuration;
        if let Some(object) = account.as_object_mut() {
            object.remove("owner");
            object.remove("name");
        }
        self.workspace["github"] = account;
    }

    fn observe_github(&mut self, snapshot: &Value) {
        let Some(remotes) = snapshot["remotes"].as_array() else {
            return;
        };
        let repository = snapshot["repository"]["path"]
            .as_str()
            .filter(|path| storage::repository_path(path))
            .unwrap_or(self.active())
            .to_owned();
        let previous = self.github_for(&repository);
        let observed = remotes
            .iter()
            .find(|remote| remote["name"] == "origin")
            .and_then(|remote| remote["url"].as_str())
            .and_then(|url| github::from_remote(url, &previous));
        let configuration = observed.unwrap_or_else(|| {
            let mut account = previous;
            if let Some(object) = account.as_object_mut() {
                object.remove("owner");
                object.remove("name");
                object.insert("gitAuthentication".into(), json!("system"));
            }
            account
        });
        self.set_github_for(&repository, configuration);
    }

    fn snapshot(&self) -> Value {
        json!({
            "repositories":self.repositories(),"repository":{"path":self.active(),"name":repository_name(self.active()),"branch":null},
            "files":[],"drafts":self.workspace["drafts"],"preferences":self.workspace["preferences"],"github":self.github(),"initialized":false
        })
    }

    fn attach(&self, mut result: Value) -> Value {
        if !result.is_object() {
            return result;
        }
        result["repositories"] = self.repositories();
        result["drafts"] = self.workspace["drafts"].clone();
        result["preferences"] = self.workspace["preferences"].clone();
        result["github"] = self.github();
        result["initialized"] = json!(true);
        result
    }

    fn register(&mut self, path: &str) -> Result<(), String> {
        self.can_register(path)?;
        let repositories = self.workspace["repositories"]
            .as_array_mut()
            .ok_or("invalid_state")?;
        if !repositories.iter().any(|known| known == path) {
            repositories.push(json!(path));
        }
        self.workspace["activeRepository"] = json!(path);
        Ok(())
    }

    fn can_register(&self, path: &str) -> Result<(), String> {
        if !storage::repository_path(path) {
            return Err("invalid_repository".into());
        }
        let repositories = self.workspace["repositories"]
            .as_array()
            .ok_or("invalid_state")?;
        if !repositories.iter().any(|known| known == path) && repositories.len() >= 64 {
            return Err("limit_exceeded".into());
        }
        Ok(())
    }

    fn forget(&mut self, path: &str) -> Result<Value, String> {
        if !storage::repository_path(path) {
            return Err("invalid_repository".into());
        }
        let repositories = self.workspace["repositories"]
            .as_array_mut()
            .ok_or("invalid_state")?;
        repositories.retain(|known| known != path);
        if let Some(configurations) = self.workspace["githubRepositories"].as_object_mut() {
            configurations.remove(path);
        }
        if self.workspace["activeRepository"] == path {
            self.workspace["activeRepository"] = self.workspace["repositories"]
                .as_array()
                .and_then(|list| list.first())
                .cloned()
                .unwrap_or_else(|| json!("."));
        }
        Ok(
            json!({"removed":true,"filesRetained":true,"repositories":self.repositories(),"activeRepository":self.active()}),
        )
    }

    fn save(&self, ctx: &mut Context<'_>) -> Result<(), String> {
        ctx.store("workspace", storage::workspace(&self.workspace)?)
    }
}

fn repository_name(path: &str) -> &str {
    if path == "." {
        "Project"
    } else {
        path.rsplit('/').next().unwrap_or(path)
    }
}

struct Envelope {
    id: Value,
    operation: String,
    args: Value,
}

fn envelope(event: &Value) -> Result<Envelope, String> {
    let id = event
        .get("id")
        .filter(|id| id.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 128))
        .ok_or("invalid_request")?
        .clone();
    let operation = event["operation"]
        .as_str()
        .filter(|s| {
            !s.is_empty() && s.len() <= 80 && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        })
        .ok_or("invalid_request")?
        .to_owned();
    let args = event.get("args").cloned().unwrap_or_else(|| json!({}));
    if !args.is_object() {
        return Err("invalid_request".into());
    }
    Ok(Envelope {
        id,
        operation,
        args,
    })
}

enum Route {
    Immediate(Value),
    Job {
        request: Request,
        projection: Option<github::Projection>,
    },
    Persist(Value),
    Publication(Box<publication::Publication>),
    Transfer(Box<git_transport::Transfer>),
    Cancel,
}

const GIT_OPERATIONS: &[&str] = &[
    "status",
    "diff",
    "image_blob",
    "image_diff",
    "history",
    "commit_files",
    "stage",
    "unstage",
    "stage_patch",
    "unstage_patch",
    "commit",
    "fetch",
    "pull",
    "push",
    "push_tag",
    "branches",
    "branches_page",
    "create_branch",
    "switch_branch",
    "rename_branch",
    "delete_branch",
    "merge",
    "rebase",
    "continue",
    "abort",
    "stashes",
    "stashes_page",
    "stash_push",
    "stash_apply",
    "stash_drop",
    "tags",
    "tags_page",
    "create_tag",
    "delete_tag",
    "remotes",
    "set_remote",
    "remove_remote",
    "get_config",
    "set_config",
    "create_repository",
    "clone_repository",
    "discard",
    "undo_commit",
    "revert",
    "cherry_pick",
    "reset",
    "squash",
    "reorder",
    "checkout_pull_request",
    "lfs_status",
    "lfs_install",
    "lfs_fetch",
    "lfs_pull",
    "lfs_track",
    "submodules",
    "submodule_update",
    "restore_discard",
    "file_history",
    "compare",
];

fn route(envelope: &Envelope, session: &mut Session) -> Result<Route, String> {
    let op = envelope.operation.as_str();
    let mut args = envelope.args.clone();
    if args
        .get("repo")
        .is_some_and(|repository| !repository.is_string())
    {
        return Err("invalid_repository".into());
    }
    let repository = args["repo"].as_str().unwrap_or(session.active()).to_owned();
    if !storage::repository_path(&repository) {
        return Err("invalid_repository".into());
    }
    if op == "cancel" {
        return Ok(Route::Cancel);
    }
    if op == "persist" {
        return Ok(Route::Persist(args.get("state").cloned().unwrap_or(args)));
    }
    if op == "repos" {
        return Ok(Route::Immediate(
            json!({"repositories":session.repositories()}),
        ));
    }
    if op == "remove_repository" {
        let path = args["path"].as_str().ok_or("invalid_repository")?;
        return Ok(Route::Immediate(session.forget(path)?));
    }
    if matches!(op, "github_login" | "github_logout" | "open_host") {
        if op != "github_login" {
            github::same_account(&args, &session.github_for(&repository))?;
        }
        if op == "open_host" {
            github::same_repository(&args, &session.github_for(&repository))?;
        }
        let result = github::host_action(op, &args, &session.github_for(&repository))?;
        if op == "github_login" {
            session.set_github_for(&repository, result["configuration"].clone());
        }
        return Ok(Route::Immediate(result));
    }
    if op == "github_config" {
        session.set_github_for(&repository, github::configuration(&args)?);
        return Ok(Route::Immediate(session.github_for(&repository)));
    }
    if op == "publish_repository" {
        return Ok(Route::Publication(Box::new(publication::Publication::new(
            &args,
            &session.github_for(&repository),
            &repository,
        )?)));
    }
    if matches!(
        op,
        "github_status"
            | "pull_requests"
            | "pull_request_details"
            | "create_pull_request"
            | "fork_repository"
            | "checks"
            | "statuses"
            | "notifications"
            | "rerun_checks"
    ) {
        github::same_account(&args, &session.github_for(&repository))?;
        if !matches!(op, "github_status" | "notifications") {
            github::same_repository(&args, &session.github_for(&repository))?;
        }
        let plan = github::plan(op, &args, &session.github_for(&repository))?;
        return Ok(Route::Job {
            request: plan.request,
            projection: Some(plan.projection),
        });
    }
    args["repo"] = json!(repository);
    if matches!(
        op,
        "add_repository" | "select_repository" | "create_repository" | "clone_repository"
    ) {
        session.can_register(args["path"].as_str().ok_or("invalid_repository")?)?;
    }
    if op == "open_file" {
        let path = args["path"].as_str().ok_or("invalid_path")?;
        if !storage::repository_path(path) || path == "." {
            return Err("invalid_path".into());
        }
        let relative = if repository == "." {
            path.to_owned()
        } else {
            format!("{repository}/{path}")
        };
        return Ok(Route::Immediate(
            json!({"hostAction":{"action":"relay_open_file","path":relative,"merge":args["merge"].as_bool().unwrap_or(false)}}),
        ));
    }
    let git_operation = if matches!(op, "add_repository" | "select_repository") {
        let path = args["path"].as_str().ok_or("invalid_repository")?;
        if !storage::repository_path(path) {
            return Err("invalid_repository".into());
        }
        args["repo"] = json!(path);
        "status"
    } else if GIT_OPERATIONS.contains(&op) {
        op
    } else {
        return Err("unsupported_operation".into());
    };
    let account = if git_operation == "clone_repository" {
        session.github()
    } else {
        session.github_for(&repository)
    };
    if git_transport::supported(git_operation) {
        github::same_account(&args, &account)?;
    }
    if git_operation == "checkout_pull_request" {
        github::same_repository(&args, &account)?;
    }
    if git_transport::supported(git_operation) && git_transport::selected(&account) {
        return Ok(Route::Transfer(Box::new(git_transport::Transfer::new(
            git_operation,
            args,
            account,
        )?)));
    }
    Ok(Route::Job {
        request: Request::Git {
            operation: git_operation.into(),
            args,
        },
        projection: None,
    })
}

struct Pending {
    job: u64,
    request: Envelope,
    projection: Option<github::Projection>,
    started: Instant,
    publication: Option<publication::Publication>,
    transfer: Option<git_transport::Transfer>,
    cancelled: bool,
}

fn response(
    ctx: &mut Context<'_>,
    id: &Value,
    result: Result<Value, String>,
) -> Result<(), String> {
    let message = match result {
        Ok(value) => json!({"kind":"response","id":id,"ok":true,"result":value}),
        Err(code) => json!({"kind":"response","id":id,"ok":false,"error":{"code":code}}),
    };
    ctx.post_message(message)
}

fn publication_failure(
    ctx: &mut Context<'_>,
    active: &Pending,
    code: String,
) -> Result<(), String> {
    let recovery = active
        .publication
        .as_ref()
        .map(publication::Publication::recovery);
    ctx.post_message(json!({"kind":"response","id":active.request.id,"ok":false,"error":{"code":code,"recovery":recovery}}))?;
    end_progress(ctx, active)
}

fn end_progress(ctx: &mut Context<'_>, active: &Pending) -> Result<(), String> {
    ctx.post_message(
        json!({"kind":"progress","active":false,"elapsedMs":active.started.elapsed().as_millis()}),
    )
}

fn finish(
    session: &mut Session,
    request: &Envelope,
    projection: Option<github::Projection>,
    result: Value,
) -> Result<Value, String> {
    if let Some(projection) = projection {
        let mut projected = github::project(projection, result)?;
        if request.operation == "pull_requests" {
            let page = request.args["page"].as_u64().unwrap_or(1);
            projected["page"] = json!(page);
            projected["nextPage"] = if projected["hasMore"] == true {
                json!(page + 1)
            } else {
                Value::Null
            };
        }
        return Ok(projected);
    }
    let op = request.operation.as_str();
    if matches!(
        op,
        "add_repository" | "select_repository" | "create_repository" | "clone_repository"
    ) {
        let path = request.args["path"].as_str().ok_or("invalid_repository")?;
        session.register(path)?;
    }
    if matches!(
        op,
        "status"
            | "add_repository"
            | "select_repository"
            | "create_repository"
            | "clone_repository"
    ) {
        session.observe_github(&result);
        Ok(session.attach(result))
    } else {
        Ok(result)
    }
}

fn poll(
    ctx: &mut Context<'_>,
    session: &mut Session,
    pending: &mut Option<Pending>,
) -> Result<(), String> {
    let Some(active) = pending.as_ref() else {
        return Ok(());
    };
    let poll = ctx.job_poll(active.job);
    if poll.as_ref().is_ok_and(|value| value["state"] == "running")
        || matches!(poll.as_ref(),Err(error) if error=="rate_limited")
    {
        return Ok(());
    }
    let mut active = pending.take().ok_or("invalid_state")?;
    let mut result = match poll {
        Err(error) => Err(error),
        Ok(value) if value["state"] == "done" => {
            if let Some(error) = value["error"].as_str() {
                Err(error.to_owned())
            } else if let Some(result) = value.get("result") {
                Ok(result.clone())
            } else {
                Err("invalid_reply".into())
            }
        }
        Ok(_) => Err("invalid_reply".into()),
    };
    if let Some(transfer) = active.transfer.as_mut() {
        match result {
            Ok(value) => match transfer.advance(&value) {
                Ok(Some(_)) if active.cancelled => {
                    response(ctx, &active.request.id, Err("cancelled".into()))?;
                    return end_progress(ctx, &active);
                }
                Ok(Some(request)) => match ctx.job_start(request) {
                    Ok(job) => {
                        active.job = job;
                        *pending = Some(active);
                        return Ok(());
                    }
                    Err(error) => {
                        response(ctx, &active.request.id, Err(error))?;
                        return end_progress(ctx, &active);
                    }
                },
                Ok(None) => {
                    result = Ok(value);
                }
                Err(error) => {
                    response(ctx, &active.request.id, Err(error))?;
                    return end_progress(ctx, &active);
                }
            },
            Err(error) => {
                response(ctx, &active.request.id, Err(error))?;
                return end_progress(ctx, &active);
            }
        }
    }
    if let Some(publication) = active.publication.as_mut() {
        let next = result.and_then(|value| publication.advance(value));
        match next {
            Ok(publication::Step::Job(_)) if active.cancelled => {
                return publication_failure(ctx, &active, "cancelled".into());
            }
            Ok(publication::Step::Job(request)) => match ctx.job_start(request) {
                Ok(job) => {
                    active.job = job;
                    *pending = Some(active);
                    return Ok(());
                }
                Err(error) => return publication_failure(ctx, &active, error),
            },
            Ok(publication::Step::Done(result)) => {
                let repository = active.request.args["repo"]
                    .as_str()
                    .unwrap_or(session.active())
                    .to_owned();
                session.set_github_for(&repository, result["configuration"].clone());
                if session.save(ctx).is_err() {
                    ctx.post_message(json!({"kind":"notice","code":"state_not_saved"}))?;
                }
                response(ctx, &active.request.id, Ok(result))?;
                return end_progress(ctx, &active);
            }
            Err(error) => return publication_failure(ctx, &active, error),
        }
    }
    let clone_account = if active.request.operation == "clone_repository" {
        Some(session.github())
    } else {
        None
    };
    let mut result =
        result.and_then(|value| finish(session, &active.request, active.projection, value));
    if result.is_ok()
        && let Some(account) = clone_account
        && let Some(url) = active.request.args["url"].as_str()
        && let Some(configuration) = github::from_remote(url, &account)
    {
        session.set_github(configuration);
        result = result.map(|snapshot| session.attach(snapshot));
    }
    // The operation has already completed. Storage failure must never turn a completed
    // commit or push into a retryable failure and cause the user to run it twice.
    if result.is_ok()
        && matches!(
            active.request.operation.as_str(),
            "add_repository" | "select_repository" | "create_repository" | "clone_repository"
        )
        && session.save(ctx).is_err()
    {
        ctx.post_message(json!({"kind":"notice","code":"state_not_saved","message":if session.locale=="ru"{"Не удалось сохранить список репозиториев. Файлы сохранены."}else{"Could not save the repository list. Local files are retained."}}))?;
    }
    response(ctx, &active.request.id, result)?;
    end_progress(ctx, &active)
}

fn main() -> std::io::Result<()> {
    serve(|ctx, task| {
        if task.command != "open"
            || !ctx.allows(Permission::Git)
            || !ctx.allows(Permission::Interactive)
        {
            return Err("permission_denied".into());
        }
        let input = ctx.open_view(template())?;
        let saved = ctx.load("workspace")?;
        // Never replace an unsupported or malformed persisted draft with an empty
        // workspace. Keep it on disk and report the restoration error to JDE.
        if !saved.is_null() {
            storage::workspace(&saved)?;
        }
        let mut session = Session::new(
            if saved.is_null() {
                storage::empty()
            } else {
                saved
            },
            &task.locale,
        );
        let mut ready = false;
        let mut pending: Option<Pending> = None;
        while !ctx.cancelled() {
            poll(ctx, &mut session, &mut pending)?;
            let event = if pending.is_some() {
                match input.recv_timeout(Duration::from_millis(80)) {
                    Ok(event) => event,
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => continue,
                }
            } else {
                match input.recv() {
                    Ok(event) => event,
                    Err(_) => break,
                }
            };
            if event["action"] == "ready" {
                if !ready {
                    ctx.post_message(
                        json!({"kind":"state","locale":session.locale,"state":session.snapshot()}),
                    )?;
                    ready = true;
                }
                continue;
            }
            if !ready {
                continue;
            }
            if event["action"] == "persist" {
                let result = storage::workspace(&event["state"]).and_then(|state| {
                    // The view does not own repository registration or GitHub origin grants.
                    session.workspace["drafts"] = state["drafts"].clone();
                    session.workspace["preferences"] = state["preferences"].clone();
                    session.save(ctx)
                });
                if result.is_err() {
                    ctx.post_message(json!({"kind":"notice","code":"state_not_saved"}))?;
                }
                continue;
            }
            if event["action"] != "relay" {
                continue;
            }
            let request = match envelope(&event) {
                Ok(request) => request,
                Err(error) => {
                    if event["id"].is_string() {
                        response(ctx, &event["id"], Err(error))?;
                    }
                    continue;
                }
            };
            // While work runs, accept cancellation and draft persistence, not a second Git
            // mutation that might race the index. The UI can retry an explicit busy read.
            if pending.is_some()
                && !matches!(
                    request.operation.as_str(),
                    "cancel" | "persist" | "repos" | "open_file" | "open_host"
                )
            {
                response(ctx, &request.id, Err("operation_busy".into()))?;
                continue;
            }
            let action = match route(&request, &mut session) {
                Ok(action) => action,
                Err(error) => {
                    response(ctx, &request.id, Err(error))?;
                    continue;
                }
            };
            match action {
                Route::Immediate(value) => {
                    if matches!(
                        request.operation.as_str(),
                        "remove_repository" | "github_config" | "github_login"
                    ) && let Err(error) = session.save(ctx)
                    {
                        response(ctx, &request.id, Err(error))?;
                        continue;
                    }
                    response(ctx, &request.id, Ok(value))?;
                }
                Route::Persist(state) => {
                    let result = storage::workspace(&state).and_then(|state| {
                        session.workspace["drafts"] = state["drafts"].clone();
                        session.workspace["preferences"] = state["preferences"].clone();
                        session.save(ctx).map(|()| json!({"saved":true}))
                    });
                    response(ctx, &request.id, result)?;
                }
                Route::Cancel => {
                    let result = if let Some(active) = pending.as_mut() {
                        let result = ctx.job_cancel(active.job);
                        if result.is_ok() {
                            active.cancelled = true;
                        }
                        result
                    } else {
                        Ok(json!({"cancelled":false}))
                    };
                    response(ctx, &request.id, result)?;
                }
                Route::Job {
                    request: host_request,
                    projection,
                } => match ctx.job_start(host_request) {
                    Ok(job) => {
                        ctx.post_message(json!({"kind":"progress","active":true,"operation":request.operation,"message":if session.locale=="ru"{"Выполняется операция…"}else{"Operation in progress…"}}))?;
                        pending = Some(Pending {
                            job,
                            request,
                            projection,
                            started: Instant::now(),
                            publication: None,
                            transfer: None,
                            cancelled: false,
                        });
                    }
                    Err(error) => response(ctx, &request.id, Err(error))?,
                },
                Route::Publication(publication) => match ctx.job_start(publication.first()) {
                    Ok(job) => {
                        ctx.post_message(json!({"kind":"progress","active":true,"operation":request.operation,"message":if session.locale=="ru"{"Проверка и публикация репозитория…"}else{"Checking and publishing repository…"}}))?;
                        pending = Some(Pending {
                            job,
                            request,
                            projection: None,
                            started: Instant::now(),
                            publication: Some(*publication),
                            transfer: None,
                            cancelled: false,
                        });
                    }
                    Err(error) => response(ctx, &request.id, Err(error))?,
                },
                Route::Transfer(mut transfer) => match transfer
                    .first()
                    .and_then(|host_request| ctx.job_start(host_request))
                {
                    Ok(job) => {
                        ctx.post_message(json!({"kind":"progress","active":true,"operation":request.operation,"message":if session.locale=="ru"{"Синхронизация репозитория…"}else{"Synchronizing repository…"}}))?;
                        pending = Some(Pending {
                            job,
                            request,
                            projection: None,
                            started: Instant::now(),
                            publication: None,
                            transfer: Some(*transfer),
                            cancelled: false,
                        });
                    }
                    Err(error) => response(ctx, &request.id, Err(error))?,
                },
            }
        }
        if let Some(active) = pending {
            let _ = ctx.job_cancel(active.job);
        }
        Ok(Value::Null)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session::new(storage::empty(), "ru")
    }
    fn request(operation: &str, args: Value) -> Envelope {
        Envelope {
            id: json!("request-1"),
            operation: operation.into(),
            args,
        }
    }

    #[test]
    fn protocol_requires_bounded_opaque_ids_and_known_operation_shape() {
        assert!(envelope(&json!({"id":"a","operation":"status","args":{}})).is_ok());
        for event in [
            json!({"id":"","operation":"status"}),
            json!({"id":1,"operation":"status"}),
            json!({"id":"a","operation":"../../bin/sh"}),
            json!({"id":"a","operation":"status","args":[]} ),
        ] {
            assert!(envelope(&event).is_err());
        }
    }

    #[test]
    fn repository_registration_requires_successful_broker_response() {
        let mut session = session();
        let request = request("add_repository", json!({"path":"samples/project"}));
        let route = route(&request, &mut session).unwrap();
        assert_eq!(session.active(), ".");
        let Route::Job {
            request: Request::Git { operation, args },
            ..
        } = route
        else {
            panic!()
        };
        assert_eq!(operation, "status");
        assert_eq!(args["repo"], "samples/project");
        finish(
            &mut session,
            &request,
            None,
            json!({"repository":{"path":"samples/project"},"files":[]}),
        )
        .unwrap();
        assert_eq!(session.active(), "samples/project");
    }

    #[test]
    fn removing_repository_never_requests_filesystem_deletion() {
        let mut session = session();
        session.register("sample").unwrap();
        let Route::Immediate(result) = route(
            &request("remove_repository", json!({"path":"sample"})),
            &mut session,
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(result["filesRetained"], true);
        assert_eq!(session.active(), ".");
    }

    #[test]
    fn block_unknown_commands_and_paths_before_broker_dispatch() {
        assert!(route(&request("run", json!({"program":"sh"})), &mut session()).is_err());
        assert!(
            route(
                &request("status", json!({"repo":"../private"})),
                &mut session()
            )
            .is_err()
        );
        assert!(
            route(
                &request("open_file", json!({"path":".git/config"})),
                &mut session()
            )
            .is_err()
        );
    }

    #[test]
    fn native_editor_handoff_keeps_project_relative_path() {
        let Route::Immediate(result) = route(
            &request(
                "open_file",
                json!({"repo":"examples/repo","path":"src/main.rs","merge":true}),
            ),
            &mut session(),
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(result["hostAction"]["path"], "examples/repo/src/main.rs");
        assert_eq!(result["hostAction"]["merge"], true);
    }

    #[test]
    fn locale_and_drafts_remain_per_repository() {
        let mut state = storage::empty();
        state["drafts"]["."] = json!({"summary":"Исправление","description":"Причина"});
        let ru = Session::new(state, "ru");
        assert_eq!(ru.locale, "ru");
        assert_eq!(ru.snapshot()["drafts"]["."]["summary"], "Исправление");
        assert_eq!(Session::new(storage::empty(), "en").locale, "en");
    }

    #[test]
    fn github_identity_never_follows_the_previous_repository() {
        let mut state = storage::empty();
        state["github"] = json!({"owner":"first","name":"one","connection":"github"});
        let mut session = Session::new(state, "en");
        session.set_github(json!({"owner":"first","name":"one","connection":"personal","origin":"https://api.github.com","gitAuthentication":"connection"}));
        assert_eq!(session.github()["name"], "one");
        session.register("second").unwrap();
        assert!(session.github()["owner"].is_null());
        assert_eq!(session.github()["gitAuthentication"], "system");
        session.observe_github(
            &json!({"remotes":[{"name":"origin","url":"https://github.com/second/two.git"}]}),
        );
        assert_eq!(session.github()["owner"], "second");
        assert_eq!(session.github()["name"], "two");
        session.register(".").unwrap();
        assert_eq!(session.github()["name"], "one");
        let restored = Session::new(storage::workspace(&session.workspace).unwrap(), "ru");
        assert_eq!(restored.github()["owner"], "first");
        assert!(!restored.workspace.to_string().contains("token"));
    }

    #[test]
    fn account_selection_changes_only_network_requests_and_never_chooses_another_repo_account() {
        let mut session = session();
        session.set_github(
            github::configuration(
                &json!({"connection":"personal","gitAuthentication":"connection"}),
            )
            .unwrap(),
        );
        assert!(matches!(
            route(&request("push", json!({})), &mut session).unwrap(),
            Route::Transfer(_)
        ));
        assert!(matches!(
            route(&request("status", json!({})), &mut session).unwrap(),
            Route::Job {
                request: Request::Git { .. },
                ..
            }
        ));
        session.register("other").unwrap();
        assert!(matches!(
            route(&request("push", json!({})), &mut session).unwrap(),
            Route::Job {
                request: Request::Git { .. },
                ..
            }
        ));
    }

    #[test]
    fn explicit_target_repository_never_uses_the_active_repository_account() {
        let mut session = session();
        session.set_github(
            github::configuration(
                &json!({"connection":"personal","gitAuthentication":"connection"}),
            )
            .unwrap(),
        );
        session.set_github_for(
            "work",
            github::configuration(&json!({"connection":"work","gitAuthentication":"system"}))
                .unwrap(),
        );
        assert!(matches!(
            route(&request("fetch", json!({"repo":"work"})), &mut session).unwrap(),
            Route::Job {
                request: Request::Git { .. },
                ..
            }
        ));
        session.set_github_for(
            "work",
            github::configuration(&json!({"connection":"work","gitAuthentication":"connection"}))
                .unwrap(),
        );
        let Route::Publication(mut publication) = route(
            &request(
                "publish_repository",
                json!({"repo":"work","name":"new","confirmed":true}),
            ),
            &mut session,
        )
        .unwrap() else {
            panic!()
        };
        publication
            .advance(json!({"repository":{"branch":"main"},"remotes":[]}))
            .unwrap();
        let publication::Step::Job(Request::ConnectedHttp { connection, .. }) = publication
            .advance(json!({"commits":[{"oid":"a"}]}))
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(connection, "work");
        assert_eq!(session.active(), ".");
        assert!(
            route(
                &request(
                    "publish_repository",
                    json!({"repo":"work","name":"new","confirmed":true,"connection":"personal"})
                ),
                &mut session
            )
            .is_err()
        );
    }

    #[test]
    fn incompatible_or_removed_origin_invalidates_stale_hosting_identity() {
        let mut session = session();
        session.set_github(github::configuration(&json!({"owner":"old","name":"repo","connection":"personal","gitAuthentication":"connection"})).unwrap());
        session.observe_github(
            &json!({"remotes":[{"name":"origin","url":"https://other.test/new/repo.git"}]}),
        );
        assert!(session.github()["owner"].is_null());
        assert_eq!(session.github()["gitAuthentication"], "system");
        assert_eq!(session.github()["connection"], "personal");
        session.set_github(github::configuration(&json!({"owner":"again","name":"repo"})).unwrap());
        session.observe_github(&json!({"remotes":[]}));
        assert!(session.github()["name"].is_null());
        assert!(
            route(
                &request("pull_requests", json!({"owner":"again","name":"repo"})),
                &mut session
            )
            .is_err()
        );
    }

    #[test]
    fn repository_capacity_is_checked_before_creating_local_files() {
        let mut state = storage::empty();
        state["repositories"] = json!((0..64).map(|n| format!("repo{n}")).collect::<Vec<_>>());
        let mut session = Session::new(state, "en");
        assert!(
            route(
                &request(
                    "clone_repository",
                    json!({"path":"new-repo","url":"https://github.com/example/repo.git"})
                ),
                &mut session
            )
            .is_err()
        );
        assert_eq!(
            session.workspace["repositories"].as_array().unwrap().len(),
            64
        );
    }

    #[test]
    fn github_pages_follow_bounded_response_size_instead_of_skipping_records() {
        let response=finish(&mut session(),&request("pull_requests",json!({"page":3})),Some(github::Projection::Pulls),json!({"status":200,"body":json!((0..5).map(|n|json!({"number":n+1})).collect::<Vec<_>>()).to_string()})).unwrap();
        assert_eq!(response["pageSize"], 5);
        assert_eq!(response["nextPage"], 4);
        for operation in ["branches_page", "tags_page", "stashes_page"] {
            assert!(matches!(
                route(&request(operation, json!({})), &mut session()).unwrap(),
                Route::Job { .. }
            ));
        }
    }

    #[test]
    fn interactive_template_is_bounded_offline_and_nonce_protected() {
        let html = template();
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<!--CSP-->"));
        assert!(html.len() <= 800 * 1024, "{}", html.len());
        assert!(!html.contains("<!--STYLE-->"));
        assert!(!html.contains("<!--MODEL-->"));
        assert!(!html.contains("<!--SCRIPT-->"));
        assert!(!html.contains("<!--LOGO-->"));
        assert!(html.contains(include_str!("../../../port/preview/icons/pebble/relay.svg")));
        assert!(html.matches("nonce=\"JDE_NONCE\"").count() >= 2);
    }
}
