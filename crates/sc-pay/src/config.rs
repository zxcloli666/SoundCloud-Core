use std::sync::Arc;

use sc_notify::Notifier;
use sc_pay_card::Fetch;

use crate::window::PayWindow;

pub const DEFAULT_PAY_BASE: &str = "https://pay.scnative.dev";
pub const DEFAULT_BOOSTY_URL: &str = "https://boosty.to/lolinamide";
pub const DEFAULT_DISCORD_URL: &str = "https://discord.gg/xQcGBP8fGG";

#[derive(Clone)]
pub struct PayConfig {
    pub base: String,
    pub boosty_url: String,
    pub discord_url: String,
    pub app_version: String,
    pub device_id: Option<String>,
    pub bundle_keys: String,
    pub language: String,
    pub tz_offset: i32,
    pub pay_window: Option<Arc<dyn PayWindow>>,
    pub card_fetch: Option<Arc<dyn Fetch>>,
    pub notifier: Option<Arc<dyn Notifier>>,
}

impl Default for PayConfig {
    fn default() -> Self {
        Self {
            base: DEFAULT_PAY_BASE.to_string(),
            boosty_url: DEFAULT_BOOSTY_URL.to_string(),
            discord_url: DEFAULT_DISCORD_URL.to_string(),
            app_version: "9.1.0".to_string(),
            device_id: None,
            bundle_keys: String::new(),
            language: "en-US".to_string(),
            tz_offset: 0,
            pay_window: None,
            card_fetch: None,
            notifier: None,
        }
    }
}
