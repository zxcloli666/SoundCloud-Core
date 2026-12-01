use std::sync::Arc;

use crate::alert::Alert;

pub type ClickHandler = Arc<dyn Fn(&str) + Send + Sync>;

pub trait Notifier: Send + Sync {
    fn show(&self, alert: Alert);
    fn on_click(&self, handler: ClickHandler);
    fn clicked(&self, id: &str);
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoopNotifier;

impl Notifier for NoopNotifier {
    fn show(&self, _alert: Alert) {}
    fn on_click(&self, _handler: ClickHandler) {}
    fn clicked(&self, _id: &str) {}
}
