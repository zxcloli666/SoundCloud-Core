use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use crate::picker::{FilePicker, OpenSpec, Picking, SaveSpec};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    Open(OpenSpec),
    Save(SaveSpec),
}

#[derive(Clone, Default)]
pub struct ScriptedPicker {
    script: Arc<Mutex<Script>>,
}

#[derive(Default)]
struct Script {
    answers: VecDeque<Vec<PathBuf>>,
    asked: Vec<Asked>,
}

impl ScriptedPicker {
    pub fn answer(&self, paths: impl IntoIterator<Item = PathBuf>) {
        self.lock().answers.push_back(paths.into_iter().collect());
    }

    pub fn cancel(&self) {
        self.lock().answers.push_back(Vec::new());
    }

    pub fn asked(&self) -> Vec<Asked> {
        self.lock().asked.clone()
    }

    fn next(&self, asked: Asked) -> Vec<PathBuf> {
        let mut script = self.lock();
        script.asked.push(asked);
        script.answers.pop_front().unwrap_or_default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Script> {
        self.script.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl FilePicker for ScriptedPicker {
    fn open(&self, spec: OpenSpec) -> Picking<Vec<PathBuf>> {
        let paths = self.next(Asked::Open(spec));
        Box::pin(async move { Ok(paths) })
    }

    fn save(&self, spec: SaveSpec) -> Picking<Option<PathBuf>> {
        let path = self.next(Asked::Save(spec)).into_iter().next();
        Box::pin(async move { Ok(path) })
    }
}
