use sc_chat::{ChatResult, ChatSettings, ReportInput, SettingsPatch, UserId};

use crate::chat::Chat;

impl Chat {
    pub(crate) async fn put_settings(&self, patch: SettingsPatch) -> ChatResult<ChatSettings> {
        self.0.runtime.put_settings(patch).await
    }

    pub(crate) async fn block(&self, user: UserId) -> ChatResult<()> {
        self.0.runtime.block(&user).await?;
        self.after_block();
        Ok(())
    }

    pub(crate) async fn unblock(&self, user: UserId) -> ChatResult<()> {
        self.0.runtime.unblock(&user).await?;
        self.after_block();
        Ok(())
    }

    pub(crate) async fn report(&self, report: ReportInput) -> ChatResult<()> {
        self.0.runtime.report(report).await
    }

    fn after_block(&self) {
        for conv in self.open_threads() {
            self.publish_thread(conv);
            self.publish_compose(conv);
        }
        self.publish_typing();
    }

    pub(crate) fn set_settings(&self, settings: Option<&ChatSettings>) {
        let slice = &self.0.slices.settings;
        if slice.read(|current| current.as_ref() != settings) {
            slice.set(settings.cloned());
        }
    }
}
