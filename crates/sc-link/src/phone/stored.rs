use sc_store::{Doc, Error, Migrations, Store};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Stored {
    pub flow: Option<Flow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Flow {
    pub id: String,
    pub started_at: u64,
}

pub(crate) fn open(store: &Store) -> Result<Doc<Stored>, Error> {
    store.doc_with::<Stored>("phone_link", Migrations::new(1))
}
