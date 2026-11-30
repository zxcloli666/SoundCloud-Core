use std::path::{Path, PathBuf};

const AUDIO_DIR: &str = "audio";
const LIKED_DIR: &str = "audio_liked";
const INCOMING_DIR: &str = "audio_incoming";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roots {
    pub audio: PathBuf,
    pub liked: PathBuf,
    pub incoming: PathBuf,
}

impl Roots {
    pub fn under(root: &Path) -> Self {
        Self {
            audio: root.join(AUDIO_DIR),
            liked: root.join(LIKED_DIR),
            incoming: root.join(INCOMING_DIR),
        }
    }

    pub(crate) fn create(&self) -> std::io::Result<()> {
        for dir in [&self.audio, &self.liked, &self.incoming] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_folders_keep_the_names_the_old_app_used() {
        let roots = Roots::under(Path::new("/cache"));
        assert_eq!(roots.audio, Path::new("/cache/audio"));
        assert_eq!(roots.liked, Path::new("/cache/audio_liked"));
        assert_eq!(roots.incoming, Path::new("/cache/audio_incoming"));
    }

    #[test]
    fn create_makes_every_folder() {
        let dir = tempfile::tempdir().unwrap();
        let roots = Roots::under(dir.path());
        roots.create().unwrap();
        assert!(roots.audio.is_dir() && roots.liked.is_dir() && roots.incoming.is_dir());
    }
}
