use std::collections::HashSet;

use sc_rpc::family_of;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Main,
    Shared,
}

pub(crate) fn allows(shares: &HashSet<String>, scope: Scope, name: &str) -> bool {
    match scope {
        Scope::Main => true,
        Scope::Shared => {
            shares.contains(name) || family_of(name).is_some_and(|prefix| shares.contains(prefix))
        }
    }
}
