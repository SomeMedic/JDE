//! Publishing is a recoverable sequence, not an atomic Git/API transaction.
//! Each broker job finishes before the next starts; no failure repeats creation.

use crate::{git_transport, github, storage};
use jde_module_sdk::{Request, Value, json};

#[derive(Clone, Copy)]
enum Stage {
    Inspect,
    History,
    Create,
    Configure,
    Push,
}

pub enum Step {
    Job(Request),
    Done(Value),
}

pub struct Publication {
    repo: String,
    branch: String,
    configuration: Value,
    create: Option<Request>,
    stage: Stage,
    created: Option<Value>,
    creation_uncertain: bool,
    configured: bool,
}

impl Publication {
    pub fn new(args: &Value, defaults: &Value, repo: &str) -> Result<Self, String> {
        if !storage::repository_path(repo) {
            return Err("invalid_repository".into());
        }
        github::same_account(args, defaults)?;
        let plan = github::plan("publish_repository", args, defaults)?;
        Ok(Self {
            repo: repo.into(),
            branch: String::new(),
            configuration: github::merged(args, defaults)?,
            create: Some(plan.request),
            stage: Stage::Inspect,
            created: None,
            creation_uncertain: false,
            configured: false,
        })
    }

    pub fn first(&self) -> Request {
        self.git("status", json!({"limit":1}))
    }

    fn git(&self, operation: &str, mut args: Value) -> Request {
        args["repo"] = json!(self.repo);
        Request::Git {
            operation: operation.into(),
            args,
        }
    }

    pub fn advance(&mut self, result: Value) -> Result<Step, String> {
        match self.stage {
            Stage::Inspect => {
                let remotes = result["remotes"].as_array().ok_or("invalid_reply")?;
                if remotes.iter().any(|remote| remote["name"] == "origin") {
                    return Err("publish_origin_exists".into());
                }
                if !result["repository"]["operation"].is_null() {
                    return Err("git_operation_in_progress".into());
                }
                self.branch = result["repository"]["branch"]
                    .as_str()
                    .filter(|s| !s.is_empty() && !s.starts_with("HEAD"))
                    .ok_or("publish_branch_required")?
                    .into();
                self.stage = Stage::History;
                Ok(Step::Job(self.git("history", json!({"limit":1}))))
            }
            Stage::History => {
                if result["commits"].as_array().is_none_or(Vec::is_empty) {
                    return Err("publish_no_commits".into());
                }
                self.stage = Stage::Create;
                // An interrupted HTTPS request can have completed remotely. Recovery
                // must ask the user to check GitHub before attempting creation again.
                self.creation_uncertain = true;
                Ok(Step::Job(self.create.take().ok_or("invalid_state")?))
            }
            Stage::Create => {
                if result["status"]
                    .as_u64()
                    .is_some_and(|s| (400..500).contains(&s))
                {
                    self.creation_uncertain = false;
                }
                let created = github::project(github::Projection::Repository, result)?;
                self.creation_uncertain = false;
                self.created = Some(created["repository"].clone());
                let full_name = created["repository"]["fullName"]
                    .as_str()
                    .ok_or("invalid_github_response")?;
                let (owner, name) = full_name.split_once('/').ok_or("invalid_github_response")?;
                self.configuration["owner"] = json!(owner);
                self.configuration["name"] = json!(name);
                let action = github::host_action("open_host", &json!({}), &self.configuration)?;
                let web = action["hostAction"]["url"]
                    .as_str()
                    .ok_or("invalid_github_response")?;
                let clone_url = format!("{web}.git");
                // Never use an API-supplied cross-origin URL for an authenticated Git
                // push, even if a compromised Enterprise endpoint returns one.
                if created["repository"]["cloneUrl"] != clone_url {
                    return Err("invalid_github_response".into());
                }
                self.stage = Stage::Configure;
                Ok(Step::Job(self.git(
                    "set_remote",
                    json!({
                        "name":"origin","url":clone_url,"expectedAbsent":true
                    }),
                )))
            }
            Stage::Configure => {
                self.configured = true;
                self.stage = Stage::Push;
                let target = self
                    .created
                    .as_ref()
                    .and_then(|repository| repository["cloneUrl"].as_str())
                    .ok_or("invalid_state")?;
                Ok(Step::Job(git_transport::request(
                    "push",
                    json!({"repo":self.repo,"remote":"origin","branch":self.branch,"publish":true,"expectedUrl":target}),
                    &self.configuration,
                    target,
                )?))
            }
            Stage::Push => Ok(Step::Done(json!({
                "published":true,"repository":self.created,"gitConfigured":true,
                "pushed":true,"branch":self.branch,"configuration":self.configuration
            }))),
        }
    }

    pub fn recovery(&self) -> Value {
        json!({
            "stage":match self.stage {Stage::Inspect=>"inspect",Stage::History=>"history",Stage::Create=>"create",Stage::Configure=>"configure",Stage::Push=>"push"},
            "remoteCreated":self.created.is_some(),"remoteCreationUncertain":self.creation_uncertain,
            "repository":self.created,"originConfigured":self.configured,"pushCompleted":false,
            "repo":self.repo,"branch":self.branch,"configuration":self.configuration,
            "retryOperation":if self.configured {Some("push")}else{None::<&str>}
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow() -> Publication {
        Publication::new(&json!({"name":"demo","confirmed":true}), &json!({}), ".").unwrap()
    }
    fn status() -> Value {
        json!({"repository":{"branch":"main","operation":null},"remotes":[]})
    }
    fn created(url: &str) -> Value {
        json!({"status":201,"body":json!({"name":"demo","full_name":"sample/demo","clone_url":url,"html_url":"https://github.com/sample/demo","private":true}).to_string()})
    }
    fn creating() -> Publication {
        let mut flow = flow();
        assert!(
            matches!(flow.advance(status()).unwrap(), Step::Job(Request::Git {operation,..}) if operation=="history")
        );
        assert!(
            matches!(flow.advance(json!({"commits":[{"oid":"a"}]})).unwrap(), Step::Job(Request::ConnectedHttp {method,..}) if method=="POST")
        );
        flow
    }

    #[test]
    fn publication_checks_existing_origin_and_history_before_creating() {
        let mut blocked = flow();
        let mut snapshot = status();
        snapshot["remotes"] = json!([{"name":"origin","url":"https://example.test/keep.git"}]);
        assert_eq!(
            blocked.advance(snapshot).err().unwrap(),
            "publish_origin_exists"
        );
        assert_eq!(blocked.recovery()["remoteCreated"], false);
        let mut empty = flow();
        empty.advance(status()).unwrap();
        assert_eq!(
            empty.advance(json!({"commits":[]})).err().unwrap(),
            "publish_no_commits"
        );
        assert_eq!(empty.recovery()["remoteCreationUncertain"], false);
    }

    #[test]
    fn successful_publication_never_overwrites_origin_and_pushes_explicit_branch() {
        let mut flow = creating();
        let Step::Job(Request::Git { operation, args }) = flow
            .advance(created("https://github.com/sample/demo.git"))
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(operation, "set_remote");
        assert_eq!(args["expectedAbsent"], true);
        let Step::Job(Request::Git { operation, args }) = flow.advance(json!({})).unwrap() else {
            panic!()
        };
        assert_eq!(operation, "push");
        assert_eq!(args["branch"], "main");
        assert_eq!(args["publish"], true);
        let Step::Done(result) = flow.advance(json!({})).unwrap() else {
            panic!()
        };
        assert_eq!(result["published"], true);
        assert_eq!(result["configuration"]["owner"], "sample");
    }

    #[test]
    fn partial_failure_retains_created_repository_and_offers_only_explicit_push_retry() {
        let mut flow = creating();
        assert_eq!(flow.recovery()["remoteCreationUncertain"], true);
        flow.advance(created("https://github.com/sample/demo.git"))
            .unwrap();
        let failed_configuration = flow.recovery();
        assert_eq!(failed_configuration["remoteCreated"], true);
        assert_eq!(failed_configuration["originConfigured"], false);
        assert!(failed_configuration["retryOperation"].is_null());
        flow.advance(json!({})).unwrap();
        let failed_push = flow.recovery();
        assert_eq!(failed_push["originConfigured"], true);
        assert_eq!(failed_push["retryOperation"], "push");
        assert_eq!(failed_push["pushCompleted"], false);
    }

    #[test]
    fn api_failure_or_cross_origin_response_cannot_reconfigure_or_push() {
        let mut denied = creating();
        assert!(denied.advance(json!({"status":403,"body":"{}"})).is_err());
        assert_eq!(denied.recovery()["remoteCreated"], false);
        assert_eq!(denied.recovery()["remoteCreationUncertain"], false);
        let mut malicious = creating();
        assert_eq!(
            malicious
                .advance(created("https://elsewhere.test/sample/demo.git"))
                .err()
                .unwrap(),
            "invalid_github_response"
        );
        assert_eq!(malicious.recovery()["originConfigured"], false);
    }

    #[test]
    fn publishing_uses_the_explicit_host_connection_for_first_push() {
        let mut flow = Publication::new(
            &json!({"name":"demo","confirmed":true}),
            &json!({"connection":"personal","gitAuthentication":"connection"}),
            ".",
        )
        .unwrap();
        flow.advance(status()).unwrap();
        flow.advance(json!({"commits":[{"oid":"a"}]})).unwrap();
        flow.advance(created("https://github.com/sample/demo.git"))
            .unwrap();
        let Step::Job(Request::ConnectedGit {
            connection,
            origin,
            operation,
            args,
        }) = flow.advance(json!({})).unwrap()
        else {
            panic!()
        };
        assert_eq!(connection, "personal");
        assert_eq!(origin, "https://api.github.com");
        assert_eq!(operation, "push");
        assert_eq!(args["expectedUrl"], "https://github.com/sample/demo.git");
    }
}
