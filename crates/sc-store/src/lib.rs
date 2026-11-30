mod atomic;
mod doc;
mod error;
mod format;
mod kv;
pub mod legacy;
mod migrate;
mod store;

pub use doc::{DEFAULT_THROTTLE, Doc, DocOptions};
pub use error::Error;
pub use kv::Kv;
pub use migrate::Migrations;
pub use store::Store;

#[cfg(test)]
mod tests;
