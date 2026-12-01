use crate::Inner;
use crate::session::Seen;

impl Inner {
    pub(crate) fn set_blocked(&self, user_id: &str, on: bool) {
        self.status.update(|status| {
            if on {
                status.blocked.insert(user_id.to_owned());
            } else {
                status.blocked.remove(user_id);
            }
        });
    }

    pub(crate) async fn refresh_blocked(&self, seen: &Seen) {
        let settings = match self.api.settings().await {
            Ok(settings) => settings,
            Err(error) => {
                tracing::info!(%error, "chat blocked list was not refreshed");
                return;
            }
        };
        if self.current(seen).is_err() {
            return;
        }
        self.status.update(|status| {
            status.blocked = settings
                .blocked
                .into_iter()
                .map(|user| user.user_id)
                .collect();
        });
    }
}
