use sc_chat::api::wire::{FileBackdropReport, FileReport, SettingsChange};
use sc_chat::sc_chat_wire::msg::is_webhook_user;
use sc_chat::{
    BackdropReport, ChatError, ChatResult, ChatSettings, ReportInput, SettingsPatch, UserCard,
    UserId,
};

use super::convert;
use crate::Runtime;
use crate::bounds::COMMENT_MAX;

impl Runtime {
    pub async fn block(&self, user_id: &str) -> ChatResult<()> {
        self.inner.api.block(user_id).await?;
        let ids = vec![user_id.to_owned()];
        let found = self
            .inner
            .blocking(move |core| Ok(convert::people(&core.store, &ids)))
            .await;
        let user = found
            .ok()
            .and_then(|mut people| people.pop())
            .unwrap_or_else(|| convert::bare(user_id));
        self.inner.set_blocked(user, true);
        Ok(())
    }

    pub async fn unblock(&self, user_id: &str) -> ChatResult<()> {
        self.inner.api.unblock(user_id).await?;
        self.inner.set_blocked(convert::bare(user_id), false);
        Ok(())
    }

    pub async fn report(&self, report: ReportInput) -> ChatResult<()> {
        let report = checked(report)?;
        self.inner.api.report(&FileReport::from(&report)).await?;
        Ok(())
    }

    pub async fn report_backdrop(&self, report: BackdropReport) -> ChatResult<()> {
        let report = BackdropReport {
            comment: comment_of(report.comment)?,
            ..report
        };
        self.inner
            .api
            .report_backdrop(&FileBackdropReport::from(&report))
            .await?;
        Ok(())
    }

    pub async fn settings(&self) -> ChatResult<ChatSettings> {
        let view = self.inner.api.settings().await?;
        let settings = ChatSettings::from(&view);
        self.inner.adopt_settings(settings.clone());
        Ok(settings)
    }

    pub async fn put_settings(&self, patch: SettingsPatch) -> ChatResult<ChatSettings> {
        let view = self
            .inner
            .api
            .put_settings(&SettingsChange::from(&patch))
            .await?;
        let settings = ChatSettings::from(&view);
        self.inner.adopt_settings(settings.clone());
        Ok(settings)
    }

    pub async fn user_card(&self, user_id: &UserId) -> ChatResult<UserCard> {
        if is_webhook_user(user_id) {
            return Err(ChatError::NotFound);
        }
        let card = UserCard::from(&self.inner.api.user_card(user_id).await?);
        let user = card.user.clone();
        self.inner
            .blocking(move |core| core.store.put_users(&[user]))
            .await?;
        Ok(card)
    }
}

pub(super) fn checked(report: ReportInput) -> ChatResult<ReportInput> {
    if report.seq_from > report.seq_to {
        return Err(ChatError::Invalid);
    }
    let comment = comment_of(report.comment)?;
    Ok(ReportInput { comment, ..report })
}

fn comment_of(comment: Option<String>) -> ChatResult<Option<String>> {
    let comment = comment
        .map(|comment| comment.trim().to_string())
        .filter(|comment| !comment.is_empty());
    match comment {
        Some(text) if text.chars().count() > COMMENT_MAX => Err(ChatError::Invalid),
        comment => Ok(comment),
    }
}
