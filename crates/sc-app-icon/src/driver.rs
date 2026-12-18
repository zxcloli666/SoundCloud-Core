use std::sync::Arc;

use image::RgbaImage;

use crate::types::AppIconPersistence;

#[derive(Debug, Clone)]
pub enum Icon {
    Preset {
        id: &'static str,
        image: Arc<RgbaImage>,
    },
    Custom {
        image: Arc<RgbaImage>,
    },
}

impl Icon {
    pub fn image(&self) -> &RgbaImage {
        match self {
            Self::Preset { image, .. } | Self::Custom { image } => image,
        }
    }

    pub fn preset(&self) -> Option<&'static str> {
        match self {
            Self::Preset { id, .. } => Some(id),
            Self::Custom { .. } => None,
        }
    }
}

pub trait AppIconDriver: Send + Sync {
    fn allows_custom(&self) -> bool;

    fn persistence(&self) -> AppIconPersistence {
        AppIconPersistence::Persistent
    }

    fn apply(&self, icon: &Icon) -> Result<(), String>;
}

pub struct NoopDriver;

impl AppIconDriver for NoopDriver {
    fn allows_custom(&self) -> bool {
        true
    }

    fn apply(&self, _icon: &Icon) -> Result<(), String> {
        Ok(())
    }
}
