use std::path::Path;

use crate::fs::write_atomic;

pub const INSTALL_FILE: &str = "diag_install.txt";

pub fn load_or_create(dir: &Path) -> String {
    let path = dir.join(INSTALL_FILE);
    if let Ok(saved) = std::fs::read_to_string(&path) {
        let trimmed = saved.trim();
        if trimmed.len() == 12 && trimmed.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            let lower = trimmed.to_ascii_lowercase();
            if lower != saved {
                let _ = write_atomic(&path, lower.as_bytes());
            }
            return lower;
        }
    }
    let id = uuid::Uuid::new_v4().simple().to_string()[..12].to_ascii_lowercase();
    let _ = write_atomic(&path, id.as_bytes());
    id
}

#[cfg(test)]
mod tests {
    use sc_diag::diag::App;
    use tempfile::TempDir;

    use super::*;

    fn is_lower_hex_12(value: &str) -> bool {
        value.len() == 12
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    }

    fn app_with_id(id: String) -> App {
        App {
            version: "1.0.0".into(),
            os: "macos".into(),
            os_version: "15.0".into(),
            arch: "aarch64".into(),
            install: "dmg".into(),
            locale: "en".into(),
            id,
        }
    }

    #[test]
    fn generates_persists_normalizes_uppercase_and_replaces_corrupt() {
        let dir = TempDir::new().unwrap();
        let first = load_or_create(dir.path());
        assert!(is_lower_hex_12(&first));
        assert_eq!(app_with_id(first.clone()).check(), Ok(()));
        assert_eq!(load_or_create(dir.path()), first);

        let path = dir.path().join(INSTALL_FILE);
        std::fs::write(&path, "A1B2C3D4E5F6\n").unwrap();
        let normalized = load_or_create(dir.path());
        assert_eq!(normalized, "a1b2c3d4e5f6");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a1b2c3d4e5f6");
        assert_eq!(app_with_id(normalized).check(), Ok(()));

        std::fs::write(&path, "not-valid-hex").unwrap();
        let replaced = load_or_create(dir.path());
        assert!(is_lower_hex_12(&replaced));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), replaced);
        assert_eq!(app_with_id(replaced).check(), Ok(()));
    }
}
