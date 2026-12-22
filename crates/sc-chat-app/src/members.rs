use sc_chat::{
    ChatError, ChatResult, ConvId, ConversationKind, Invite, InviteOptions, Member, MemberRole,
    MemberState, UserId, is_star_chat,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::Chat;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatMember {
    pub user_id: UserId,
    pub role: MemberRole,
    pub state: MemberState,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatMembers {
    pub list: Vec<ChatMember>,
    pub can_invite: bool,
    pub can_manage: bool,
    pub invites: Vec<Invite>,
}

impl Chat {
    pub(crate) async fn load_members(&self, conv: ConvId) {
        match self.0.runtime.members(conv).await {
            Ok(members) => self.adopt_members(conv, members).await,
            Err(error) => tracing::info!(%error, "chat members were not read"),
        }
    }

    pub(crate) async fn adopt_members(&self, conv: ConvId, members: Vec<Member>) {
        for member in &members {
            self.publish_user(&member.user, None);
        }
        {
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv) else {
                return;
            };
            thread.members = members;
        }
        self.publish_members(conv);
        self.know_people(conv).await;
    }

    pub(crate) async fn member_add(&self, conv: ConvId, users: Vec<UserId>) -> ChatResult<()> {
        if is_star_chat(conv) {
            return Err(ChatError::Invalid);
        }
        let members = self.0.runtime.add_members(conv, users).await?;
        self.adopt_members(conv, members).await;
        Ok(())
    }

    pub(crate) async fn member_remove(&self, conv: ConvId, user: UserId) -> ChatResult<()> {
        let me = self.0.status.borrow().chat.user_id.clone();
        if is_star_chat(conv) && me.as_deref() == Some(user.as_str()) {
            return Err(ChatError::Invalid);
        }
        self.0.runtime.remove_member(conv, user.clone()).await?;
        {
            let mut state = self.state();
            if let Some(thread) = state.threads.get_mut(&conv) {
                thread.members.retain(|member| member.user.id != user);
            }
        }
        self.publish_members(conv);
        Ok(())
    }

    pub(crate) async fn member_role(
        &self,
        conv: ConvId,
        user: UserId,
        role: MemberRole,
    ) -> ChatResult<()> {
        let changed = self.0.runtime.set_role(conv, user, role).await?;
        {
            let mut state = self.state();
            if let Some(thread) = state.threads.get_mut(&conv) {
                match thread
                    .members
                    .iter_mut()
                    .find(|member| member.user.id == changed.user.id)
                {
                    Some(member) => *member = changed,
                    None => thread.members.push(changed),
                }
            }
        }
        self.publish_members(conv);
        Ok(())
    }

    pub(crate) async fn invite_create(
        &self,
        conv: ConvId,
        options: InviteOptions,
    ) -> ChatResult<Invite> {
        if is_star_chat(conv) {
            return Err(ChatError::Invalid);
        }
        let invite = self.0.runtime.invite_create(conv, options).await?;
        {
            let mut state = self.state();
            if let Some(thread) = state.threads.get_mut(&conv) {
                thread.invites.push(invite.clone());
            }
        }
        self.publish_members(conv);
        Ok(invite)
    }

    pub(crate) async fn invite_revoke(&self, conv: ConvId, token: String) -> ChatResult<()> {
        self.0.runtime.invite_revoke(&token).await?;
        {
            let mut state = self.state();
            if let Some(thread) = state.threads.get_mut(&conv) {
                thread.invites.retain(|invite| invite.token != token);
            }
        }
        self.publish_members(conv);
        Ok(())
    }

    pub(crate) fn publish_members(&self, conv: ConvId) {
        if !self.drawing() {
            return;
        }
        let state = self.state();
        let view = {
            let Some(thread) = state.threads.get(&conv) else {
                return;
            };
            let star = is_star_chat(conv);
            let manage = thread.summary.as_ref().is_some_and(|summary| {
                summary.kind == ConversationKind::Group
                    && matches!(summary.role, MemberRole::Owner | MemberRole::Admin)
                    && summary.state == MemberState::Active
            });
            ChatMembers {
                list: thread
                    .members
                    .iter()
                    .map(|member| ChatMember {
                        user_id: member.user.id.clone(),
                        role: member.role,
                        state: member.state,
                    })
                    .collect(),
                can_invite: manage && !star,
                can_manage: manage,
                invites: if star {
                    Vec::new()
                } else {
                    thread.invites.clone()
                },
            }
        };
        let family = &self.0.slices.members;
        let key = conv.to_string();
        if family
            .read(&key, |current| *current != view)
            .unwrap_or(true)
        {
            family.set(&key, view);
        }
    }
}
