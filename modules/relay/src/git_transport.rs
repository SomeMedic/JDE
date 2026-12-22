//! Select a host-owned HTTPS credential without putting it into Git arguments.
//! Selected-account failure never retries through another credential helper.

use crate::github;
use jde_module_sdk::{Request, Value, json};

pub fn supported(operation: &str) -> bool {
    matches!(
        operation,
        "clone_repository" | "fetch" | "pull" | "push" | "push_tag" | "checkout_pull_request"
    )
}

pub fn selected(configuration: &Value) -> bool {
    configuration["gitAuthentication"] == "connection"
}

pub fn request(
    operation: &str,
    args: Value,
    configuration: &Value,
    target: &str,
) -> Result<Request, String> {
    if !supported(operation) {
        return Err("unsupported_operation".into());
    }
    if !selected(configuration)
        || !target
            .get(..8)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
    {
        return Ok(Request::Git {
            operation: operation.into(),
            args,
        });
    }
    let configuration = github::configuration(configuration)?;
    let origin = configuration["origin"]
        .as_str()
        .ok_or("invalid_github_origin")?;
    let git_origin = if origin == "https://api.github.com" {
        "https://github.com"
    } else {
        origin
    };
    if github::https_origin(target).as_deref() != Ok(git_origin) {
        return Err("git_connection_origin_mismatch".into());
    }
    Ok(Request::ConnectedGit {
        connection: configuration["connection"]
            .as_str()
            .ok_or("invalid_connection")?
            .into(),
        origin: origin.into(),
        operation: operation.into(),
        args,
    })
}

/// A selected connection inspects the actual named remote immediately before
/// transfer. The host checks origin and expected URL again under its repo lock.
pub struct Transfer {
    operation: String,
    args: Value,
    configuration: Value,
    initial: Option<Request>,
    inspecting: bool,
}

impl Transfer {
    pub fn new(operation: &str, args: Value, configuration: Value) -> Result<Self, String> {
        let inspecting = operation != "clone_repository";
        let initial = if inspecting {
            if args["all"] == true {
                return Err("git_connection_multiple_remotes".into());
            }
            Request::Git {
                operation: "remotes".into(),
                args: json!({"repo":args["repo"]}),
            }
        } else {
            request(
                operation,
                args.clone(),
                &configuration,
                args["url"].as_str().ok_or("invalid_git_request")?,
            )?
        };
        Ok(Self {
            operation: operation.into(),
            args,
            configuration,
            initial: Some(initial),
            inspecting,
        })
    }

    pub fn first(&mut self) -> Result<Request, String> {
        self.initial.take().ok_or_else(|| "invalid_state".into())
    }

    pub fn advance(&mut self, result: &Value) -> Result<Option<Request>, String> {
        if !self.inspecting {
            return Ok(None);
        }
        let remote = self.args["remote"].as_str().unwrap_or("origin");
        let remotes = result.as_array().ok_or("invalid_reply")?;
        let destination = remotes
            .iter()
            .find(|candidate| candidate["name"] == remote)
            .ok_or("git_remote_not_found")?;
        let target = if matches!(self.operation.as_str(), "push" | "push_tag") {
            let urls = destination["pushUrls"].as_array().ok_or("invalid_reply")?;
            if urls.len() != 1 {
                return Err("git_multiple_push_urls".into());
            }
            urls[0].as_str().ok_or("invalid_reply")?
        } else {
            destination["url"].as_str().ok_or("invalid_reply")?
        };
        if self
            .args
            .get("expectedUrl")
            .is_some_and(|expected| expected.as_str() != Some(target))
        {
            return Err("git_remote_changed".into());
        }
        let mut args = self.args.clone();
        args["remote"] = json!(remote);
        args["expectedUrl"] = json!(target);
        let next = request(&self.operation, args, &self.configuration, target)?;
        self.inspecting = false;
        Ok(Some(next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account() -> Value {
        json!({"connection":"personal","origin":"https://api.github.com","gitAuthentication":"connection"})
    }

    #[test]
    fn matching_https_uses_named_host_account_for_every_transfer() {
        for operation in [
            "clone_repository",
            "fetch",
            "pull",
            "push",
            "push_tag",
            "checkout_pull_request",
        ] {
            let Request::ConnectedGit {
                connection,
                origin,
                operation: actual,
                args,
            } = request(
                operation,
                json!({"repo":"."}),
                &account(),
                "https://github.com/sample/repo.git",
            )
            .unwrap()
            else {
                panic!()
            };
            assert_eq!(connection, "personal");
            assert_eq!(origin, "https://api.github.com");
            assert_eq!(actual, operation);
            assert_eq!(args, json!({"repo":"."}));
            assert!(!args.to_string().contains("authorization"));
        }
    }

    #[test]
    fn ssh_local_and_explicit_system_auth_do_not_receive_connection_metadata() {
        for target in [
            "git@github.com:sample/repo.git",
            "ssh://git@github.com/sample/repo.git",
            "fixtures/bare",
        ] {
            assert!(matches!(
                request(
                    "clone_repository",
                    json!({"url":target}),
                    &account(),
                    target
                )
                .unwrap(),
                Request::Git { .. }
            ));
        }
        assert!(matches!(
            request(
                "push",
                json!({}),
                &json!({"gitAuthentication":"system"}),
                "https://github.com/sample/repo.git"
            )
            .unwrap(),
            Request::Git { .. }
        ));
    }

    #[test]
    fn selected_account_cannot_follow_another_origin_or_enterprise_account() {
        for target in [
            "https://github.com.evil.test/sample/repo.git",
            "https://other.test/team/repo.git",
        ] {
            assert_eq!(
                request("push", json!({}), &account(), target)
                    .err()
                    .unwrap(),
                "git_connection_origin_mismatch"
            );
        }
        let enterprise = json!({"origin":"https://git.example.test:8443","connection":"work","gitAuthentication":"connection"});
        assert!(
            matches!(request("pull",json!({}),&enterprise,"https://git.example.test:8443/team/repo.git").unwrap(),Request::ConnectedGit {connection,..} if connection=="work")
        );
        assert!(
            request(
                "pull",
                json!({}),
                &enterprise,
                "https://git.example.test/team/repo.git"
            )
            .is_err()
        );
        assert!(
            request(
                "pull",
                json!({}),
                &enterprise,
                "https://github.com/team/repo.git"
            )
            .is_err()
        );
    }

    #[test]
    fn live_remote_is_inspected_and_pinned_before_transferring() {
        let mut transfer = Transfer::new(
            "push",
            json!({"repo":"second","remote":"upstream"}),
            account(),
        )
        .unwrap();
        assert!(
            matches!(transfer.first().unwrap(),Request::Git {operation,..} if operation=="remotes")
        );
        let next=transfer.advance(&json!([{"name":"origin","url":"https://other.test/skip.git"},{"name":"upstream","url":"https://github.com/team/repo.git","pushUrls":["https://github.com/team/repo.git"]}])).unwrap().unwrap();
        let Request::ConnectedGit { args, .. } = next else {
            panic!()
        };
        assert_eq!(args["expectedUrl"], "https://github.com/team/repo.git");
        assert_eq!(args["remote"], "upstream");
        assert!(transfer.advance(&json!({"ok":true})).unwrap().is_none());
        let mut recovery = Transfer::new(
            "push",
            json!({"repo":".","expectedUrl":"https://github.com/original/repo.git"}),
            account(),
        )
        .unwrap();
        assert_eq!(
            recovery
                .advance(&json!([{"name":"origin","url":"https://github.com/other/repo.git","pushUrls":["https://github.com/other/repo.git"]}]))
                .err()
                .unwrap(),
            "git_remote_changed"
        );
    }

    #[test]
    fn canonical_https_origin_accepts_equivalent_spelling_but_not_different_port() {
        let equivalent = json!({"origin":"HTTPS://API.GITHUB.COM:00443/","connection":"personal","gitAuthentication":"connection"});
        let Request::ConnectedGit { origin, .. } = request(
            "push",
            json!({}),
            &equivalent,
            "https://GITHUB.COM:443/team/repo.git",
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(origin, "https://api.github.com");
        assert!(
            request(
                "push",
                json!({}),
                &equivalent,
                "https://github.com:444/team/repo.git"
            )
            .is_err()
        );
    }

    #[test]
    fn transport_uses_actual_push_destination_and_rejects_multiple_targets() {
        let mut ssh = Transfer::new("push", json!({"repo":"."}), account()).unwrap();
        let request=ssh.advance(&json!([{"name":"origin","url":"https://github.com/team/repo.git","pushUrls":["git@github.com:team/repo.git"]}])).unwrap().unwrap();
        let Request::Git { args, .. } = request else {
            panic!()
        };
        assert_eq!(args["expectedUrl"], "git@github.com:team/repo.git");
        let mut multiple = Transfer::new("push", json!({"repo":"."}), account()).unwrap();
        assert_eq!(multiple.advance(&json!([{"name":"origin","url":"https://github.com/team/repo.git","pushUrls":["https://github.com/a/one.git","https://github.com/a/two.git"]}])).err().unwrap(),"git_multiple_push_urls");
    }

    #[test]
    fn private_pull_request_checkout_uses_the_selected_fetch_origin() {
        let mut transfer = Transfer::new(
            "checkout_pull_request",
            json!({"repo":"work","number":17,"confirmed":true}),
            account(),
        )
        .unwrap();
        let Request::Git { operation, args } = transfer.first().unwrap() else {
            panic!()
        };
        assert_eq!(operation, "remotes");
        assert_eq!(args["repo"], "work");
        let Request::ConnectedGit {
            connection,
            operation,
            args,
            ..
        } = transfer
            .advance(&json!([{"name":"origin","url":"https://github.com/team/private.git","pushUrls":["git@other.test:team/private.git"]}]))
            .unwrap()
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(operation, "checkout_pull_request");
        assert_eq!(connection, "personal");
        assert_eq!(args["expectedUrl"], "https://github.com/team/private.git");
        assert_eq!(args["number"], 17);
        assert_eq!(args["confirmed"], true);
    }
}
