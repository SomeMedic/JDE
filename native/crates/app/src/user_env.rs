//! Share one login-shell lookup across all windows, without mutating the process
//! environment while GPUI and the launch listener are running.
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use futures::{channel::oneshot, future::Shared};

type Variables = HashMap<String, String>;
type Lookup = Shared<oneshot::Receiver<Result<Arc<Variables>, LookupError>>>;
static LOGIN: OnceLock<Lookup> = OnceLock::new();

/// The login-shell worker can finish before the display language is set.
/// Keep its result as data until the first window asks for the message.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LookupError {
    #[cfg(unix)]
    Timeout,
    #[cfg(unix)]
    System(String),
    #[cfg(unix)]
    Exit { code: String, signal: String },
    WorkerStopped,
}

impl LookupError {
    fn message(&self) -> String {
        match self {
            #[cfg(unix)]
            Self::Timeout => crate::nls::tr("Unable to resolve your shell environment in a reasonable time. Please review your shell configuration and restart.").into(),
            #[cfg(unix)]
            Self::System(error) => crate::nls::format("Unable to resolve your shell environment: {0}", &[error]),
            #[cfg(unix)]
            Self::Exit { code, signal } => {
                let cause = crate::nls::format("Unexpected exit code from spawned shell (code {0}, signal {1})", &[code, signal]);
                crate::nls::format("Unable to resolve your shell environment: {0}", &[&cause])
            }
            Self::WorkerStopped => crate::nls::tr("Unable to resolve your shell environment: worker stopped").into(),
        }
    }
}

#[cfg(unix)]
pub fn start(force_disable: bool, user_data: &Path) -> std::io::Result<()> {
    use config::{configuration::Overrides, registry::Registry, service::Settings};

    if force_disable || std::env::var("VSCODE_CLI").as_deref() == Ok("1") {
        return Ok(());
    }
    let user = user_data.join("User");
    let result = lookup(move || {
        let settings = Settings::load(Registry::with_extensions(&[]), user, None);
        let timeout = crate::shell_env::resolution_timeout(settings.get_value(Some("application.shellEnvironmentResolutionTimeout"), &Overrides::default()));
        crate::shell_env::resolve_shell_env(&inherited().collect(), false, timeout).unwrap_or_else(|| Ok(Variables::new()))
    })?;
    assert!(LOGIN.set(result).is_ok(), "login shell started twice");
    Ok(())
}

#[cfg(windows)]
pub fn start(_force_disable: bool, _user_data: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(any(unix, test))]
fn lookup(resolve: impl FnOnce() -> Result<Variables, LookupError> + Send + 'static) -> std::io::Result<Lookup> {
    use futures::FutureExt;
    let (sender, receiver) = oneshot::channel();
    std::thread::Builder::new().name("login-shell".into()).spawn(move || {
        let _ = sender.send(resolve().map(Arc::new));
    })?;
    Ok(receiver.shared())
}

pub fn pending() -> bool {
    LOGIN.get().is_some_and(|login| login.peek().is_none())
}

/// A failed lookup falls back to inherited variables. Only the first window reports it.
pub async fn ready() -> Option<String> {
    match LOGIN.get()?.clone().await {
        Ok(result) => result.err().map(|error| error.message()),
        Err(_) => Some(LookupError::WorkerStopped.message()),
    }
}

fn resolved() -> Option<&'static Variables> {
    let Ok(Ok(variables)) = LOGIN.get()?.peek()? else { return None };
    Some(variables)
}

fn inherited() -> impl Iterator<Item = (String, String)> {
    std::env::vars_os().filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
}

pub fn overlay() -> impl Iterator<Item = (String, String)> {
    resolved().into_iter().flatten().map(|(key, value)| (key.clone(), value.clone()))
}

pub fn vars() -> impl Iterator<Item = (String, String)> {
    inherited().chain(overlay())
}

pub fn var(key: &str) -> Option<String> {
    resolved().and_then(|env| env.get(key).cloned()).or_else(|| std::env::var(key).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;

    #[test]
    fn slow_login_does_not_block_start_and_all_windows_share_one_result() {
        let (send, wait) = oneshot::channel();
        let login = lookup(move || {
            block_on(wait).unwrap();
            Ok(Variables::from([("PATH".into(), "/sdk/bin".into())]))
        }).unwrap();
        let second = login.clone();
        assert!(login.peek().is_none());
        send.send(()).unwrap();
        let first = block_on(login.clone()).unwrap().unwrap();
        assert_eq!(first["PATH"], "/sdk/bin");
        assert!(Arc::ptr_eq(&first, &block_on(second).unwrap().unwrap()));
        assert!(login.peek().is_some());
    }

    #[test]
    fn failed_login_releases_every_waiter() {
        let login = lookup(|| Err(LookupError::WorkerStopped)).unwrap();
        let (first, second) = block_on(futures::future::join(login.clone(), login));
        assert_eq!(first.unwrap().unwrap_err(), LookupError::WorkerStopped);
        assert_eq!(second.unwrap().unwrap_err(), LookupError::WorkerStopped);
    }

    #[cfg(unix)]
    #[test]
    fn login_errors_use_the_window_language_after_the_worker_returns() {
        let login = lookup(|| Err(LookupError::System("bad {0}/shell".into()))).unwrap();
        let error = block_on(login).unwrap().unwrap_err();
        assert_eq!(error.message(), "Unable to resolve your shell environment: bad {0}/shell");
        let _ru = crate::nls::test_pack::russian();
        assert_eq!(error.message(), "Не удалось загрузить окружение оболочки: bad {0}/shell");
        assert!(LookupError::Timeout.message().starts_with("Истекло время"));
        assert!(LookupError::WorkerStopped.message().starts_with("Не удалось"));
    }
}
