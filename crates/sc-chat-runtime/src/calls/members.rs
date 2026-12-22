use sc_chat::api::wire::{MemberChange, MemberView, NewInvite};
use sc_chat::{
    ChatError, ChatRequest, ChatResult, ConvId, ConversationSummary, Invite, InviteOptions, Member,
    MemberRole, UserId, is_star_chat,
};

use super::convert;
use crate::Runtime;

impl Runtime {
    pub async fn members(&self, conversation_id: ConvId) -> ChatResult<Vec<Member>> {
        match self.inner.api.members(conversation_id).await {
            Ok(views) => self.adopt_members(conversation_id, views).await,
            Err(ChatError::Offline) => {
                self.inner
                    .blocking(move |core| core.store.members(conversation_id))
                    .await
            }
            Err(error) => Err(error),
        }
    }

    pub async fn add_members(
        &self,
        conversation_id: ConvId,
        users: Vec<UserId>,
    ) -> ChatResult<Vec<Member>> {
        if is_star_chat(conversation_id) || users.is_empty() {
            return Err(ChatError::Invalid);
        }
        self.inner.api.add_members(conversation_id, &users).await?;
        self.kick();
        self.members(conversation_id).await
    }

    pub async fn remove_member(&self, conversation_id: ConvId, user_id: UserId) -> ChatResult<()> {
        self.inner
            .api
            .remove_member(conversation_id, &user_id, false)
            .await?;
        self.kick();
        Ok(())
    }

    pub async fn set_role(
        &self,
        conversation_id: ConvId,
        user_id: UserId,
        role: MemberRole,
    ) -> ChatResult<Member> {
        if is_star_chat(conversation_id) && role == MemberRole::Owner {
            return Err(ChatError::Invalid);
        }
        let change = MemberChange {
            role: Some(role),
            unban: false,
        };
        let views = self
            .inner
            .api
            .update_member(conversation_id, &user_id, &change)
            .await?;
        self.adopt_members(conversation_id, views)
            .await?
            .into_iter()
            .find(|member| member.user.id == user_id)
            .ok_or(ChatError::NotFound)
    }

    pub async fn requests(&self) -> ChatResult<Vec<ChatRequest>> {
        let listed = self.inner.api.requests().await?;
        self.inner
            .blocking(move |core| {
                let senders: Vec<UserId> = listed
                    .requests
                    .iter()
                    .map(|view| view.from.clone())
                    .collect();
                let people = convert::people(&core.store, &senders);
                let mut requests = listed
                    .requests
                    .iter()
                    .zip(people)
                    .map(|(view, from)| {
                        let stored = core.store.conversation(view.conversation_id)?;
                        Ok(convert::request(view, stored, from))
                    })
                    .collect::<ChatResult<Vec<_>>>()?;
                requests.retain(convert::pending);
                Ok(requests)
            })
            .await
    }

    pub async fn invite_create(
        &self,
        conversation_id: ConvId,
        options: InviteOptions,
    ) -> ChatResult<Invite> {
        if is_star_chat(conversation_id) {
            return Err(ChatError::Invalid);
        }
        let body = NewInvite {
            expires_in_s: options.expires_in_s,
            uses: options.uses,
        };
        let view = self.inner.api.create_invite(conversation_id, &body).await?;
        Ok(Invite::from(&view))
    }

    pub async fn invite_revoke(&self, token: &str) -> ChatResult<()> {
        self.inner.api.revoke_invite(token).await
    }

    pub async fn invite_join(&self, token: &str) -> ChatResult<ConversationSummary> {
        let joined = self.inner.api.join_invite(token).await?;
        self.kick();
        self.refresh_conversation(joined.conversation_id).await
    }

    async fn adopt_members(
        &self,
        conversation_id: ConvId,
        views: Vec<MemberView>,
    ) -> ChatResult<Vec<Member>> {
        self.inner
            .blocking(move |core| {
                let ids: Vec<UserId> = views.iter().map(|view| view.user_id.clone()).collect();
                let members: Vec<Member> = views
                    .iter()
                    .zip(convert::people(&core.store, &ids))
                    .map(|(view, user)| convert::member(view, user))
                    .collect();
                core.store.put_members(conversation_id, &members)?;
                Ok(members)
            })
            .await
    }
}
