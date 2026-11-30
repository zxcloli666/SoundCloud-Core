use std::path::Path;

use sc_store::{Doc, Error, Migrations, Store};
use serde::{Deserialize, Serialize};

use crate::legacy;

const DOC_NAME: &str = "auth";
const DOC_VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Stored {
    pub token: Option<String>,
    pub premium: bool,
}

impl Stored {
    pub(crate) fn signed_in(token: String, premium: bool) -> Self {
        Self {
            token: Some(token),
            premium,
        }
    }

    fn usable(&self) -> bool {
        self.token.as_deref().is_some_and(usable)
    }
}

pub(crate) fn usable(token: &str) -> bool {
    let token = token.trim();
    !token.is_empty() && token != "undefined" && token != "null"
}

pub(crate) fn open(store: &Store, data_dir: &Path) -> Result<Doc<Stored>, Error> {
    let existed = store.root().join(format!("{DOC_NAME}.json")).exists();
    let doc = store.doc_with::<Stored>(DOC_NAME, Migrations::new(DOC_VERSION))?;
    if !existed && let Some(imported) = legacy::import(data_dir) {
        doc.set(imported);
    }
    if !doc.read(Stored::usable) && doc.get() != Stored::default() {
        doc.set(Stored::default());
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_tokens_are_not_sessions() {
        assert!(usable("abc"));
        for token in ["", "  ", "undefined", "null"] {
            assert!(!usable(token), "{token:?}");
        }
    }
}
