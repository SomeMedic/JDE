//! Cross-layer source checks intentionally fail when a visible operation loses
//! its broker dispatch. Real Git fixtures remain in the host broker's tests.

use std::collections::BTreeSet;

const BROKER: &str = include_str!("../../../native/crates/jde-modules/src/broker/git.rs");
const MUTATIONS: &str = include_str!("../../../native/crates/jde-modules/src/broker/git/mutate.rs");

fn names(source: &str) -> impl Iterator<Item = String> + '_ {
    source
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|value| {
            !value.is_empty() && value.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        })
        .map(str::to_owned)
}

fn dispatch_names(source: &str) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    let mut pattern = Vec::new();
    for line in source.lines().map(str::trim) {
        if !line.starts_with('"') && !line.starts_with('|') {
            pattern.clear();
            continue;
        }
        let (left, complete) = match line.split_once("=>") {
            Some((left, _)) => (left, true),
            None => (line, false),
        };
        pattern.extend(names(left));
        if complete {
            result.extend(pattern.drain(..));
        }
    }
    result
}

#[test]
fn every_module_git_operation_has_an_actual_host_dispatch_or_creation_alias() {
    let mutation_dispatch = MUTATIONS
        .split("pub(super) fn create(")
        .next()
        .expect("broker mutation dispatch");
    let mut supported = dispatch_names(BROKER);
    supported.extend(dispatch_names(mutation_dispatch));
    let creation = BROKER
        .split("let creating = matches!(")
        .nth(1)
        .and_then(|source| source.split(';').next())
        .expect("explicit repository creation aliases");
    supported.extend(names(creation));
    let missing: Vec<_> = super::GIT_OPERATIONS
        .iter()
        .filter(|operation| !supported.contains(**operation))
        .copied()
        .collect();
    assert!(
        missing.is_empty(),
        "Git operations without dispatch: {missing:?}"
    );
}

#[test]
fn selected_account_operations_are_allowed_by_the_connected_host_boundary() {
    let connected = BROKER
        .split("pub(super) fn handle_connected(")
        .nth(1)
        .and_then(|source| source.split("fn handle_with_auth(").next())
        .expect("host ConnectedGit boundary");
    let supported: BTreeSet<_> = names(connected).collect();
    for operation in super::GIT_OPERATIONS {
        if super::git_transport::supported(operation) {
            assert!(
                supported.contains(*operation),
                "ConnectedGit denies {operation}"
            );
        }
    }
}
