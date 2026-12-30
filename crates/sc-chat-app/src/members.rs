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
    fn member_version(&self, conv: ConvId) -> Option<(u64, u64)> {
        self.state()
            .threads
            .get(&conv)
            .map(|t| (t.opened, t.members_rev))
    }

    pub(crate) async fn load_members(&self, conv: ConvId) {
        let version = {
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv) else {
                return;
            };
            thread.members_rev += 1;
            (thread.opened, thread.members_rev)
        };
        match self.0.runtime.members(conv).await {
            Ok(members) => {
                self.adopt_members(conv, members, version).await;
            }
            Err(error) => tracing::info!(%error, "chat members were not read"),
        }
    }

    async fn adopt_members(&self, conv: ConvId, members: Vec<Member>, version: (u64, u64)) -> bool {
        let users = {
            let mut state = self.state();
            let Some(thread) = state
                .threads
                .get_mut(&conv)
                .filter(|t| (t.opened, t.members_rev) == version)
            else {
                return false;
            };
            thread.members_rev += 1;
            thread.members = members;
            thread
                .members
                .iter()
                .map(|m| m.user.clone())
                .collect::<Vec<_>>()
        };
        for user in users {
            self.publish_user(&user, None);
        }
        self.publish_members(conv);
        self.know_people(conv).await;
        true
    }

    pub(crate) async fn member_add(&self, conv: ConvId, users: Vec<UserId>) -> ChatResult<()> {
        if is_star_chat(conv) {
            return Err(ChatError::Invalid);
        }
        let version = self.member_version(conv);
        let members = self.0.runtime.add_members(conv, users).await?;
        if let Some(version) = version
            && !self.adopt_members(conv, members, version).await
            && self
                .member_version(conv)
                .is_some_and(|(opened, _)| opened == version.0)
        {
            self.load_members(conv).await;
        }
        Ok(())
    }

    pub(crate) async fn member_remove(&self, conv: ConvId, user: UserId) -> ChatResult<()> {
        let me = self.0.status.borrow().chat.user_id.clone();
        if is_star_chat(conv) && me.as_deref() == Some(user.as_str()) {
            return Err(ChatError::Invalid);
        }
        let version = self.member_version(conv);
        self.0.runtime.remove_member(conv, user.clone()).await?;
        self.change_member(conv, version, |members| {
            members.retain(|member| member.user.id != user);
        })
        .await;
        Ok(())
    }

    pub(crate) async fn member_role(
        &self,
        conv: ConvId,
        user: UserId,
        role: MemberRole,
    ) -> ChatResult<()> {
        let version = self.member_version(conv);
        let changed = self.0.runtime.set_role(conv, user, role).await?;
        self.change_member(conv, version, |members| {
            match members
                .iter_mut()
                .find(|member| member.user.id == changed.user.id)
            {
                Some(member) => *member = changed,
                None => members.push(changed),
            }
        })
        .await;
        Ok(())
    }

    async fn change_member(
        &self,
        conv: ConvId,
        version: Option<(u64, u64)>,
        apply: impl FnOnce(&mut Vec<Member>),
    ) {
        let Some((opened, rev)) = version else {
            return;
        };
        let changed = {
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv).filter(|t| t.opened == opened) else {
                return;
            };
            if thread.members_rev == rev {
                thread.members_rev += 1;
                apply(&mut thread.members);
                true
            } else {
                false
            }
        };
        if changed {
            self.publish_members(conv);
        } else {
            self.load_members(conv).await;
        }
    }

    pub(crate) async fn invite_create(
        &self,
        conv: ConvId,
        options: InviteOptions,
    ) -> ChatResult<Invite> {
        if is_star_chat(conv) {
            return Err(ChatError::Invalid);
        }
        let opened = self.member_version(conv).map(|v| v.0);
        let invite = self.0.runtime.invite_create(conv, options).await?;
        {
            let mut state = self.state();
            if let Some(thread) = state
                .threads
                .get_mut(&conv)
                .filter(|t| Some(t.opened) == opened)
            {
                thread.invites.push(invite.clone());
            }
        }
        self.publish_members(conv);
        Ok(invite)
    }

    pub(crate) async fn invite_revoke(&self, conv: ConvId, token: String) -> ChatResult<()> {
        let opened = self.member_version(conv).map(|v| v.0);
        self.0.runtime.invite_revoke(&token).await?;
        {
            let mut state = self.state();
            if let Some(thread) = state
                .threads
                .get_mut(&conv)
                .filter(|t| Some(t.opened) == opened)
            {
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
