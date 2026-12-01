mod offsets;
mod own;

use std::fs;
use std::path::Path;

pub(crate) use offsets::import as import_offsets;
pub(crate) use own::import as import_own;

fn read(data_dir: &Path, file: &str) -> Option<Vec<u8>> {
    fs::read(data_dir.join(file)).ok()
}
