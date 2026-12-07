use sc_chat::embeds::validate;
use sc_chat::{ConvId, EMBEDS_MAX, Embed};
use sc_rpc::RpcError;

use super::Compose;
use super::text::closed;
use crate::chat::Chat;

impl Chat {
    pub(crate) fn compose_attach_embed(&self, conv: ConvId, embed: Embed) -> Result<(), RpcError> {
        let valid =
            validate(&embed).map_err(|_| RpcError::new("invalid", "the embed is not valid"))?;
        let max = self
            .0
            .status
            .borrow()
            .config
            .as_ref()
            .map_or(EMBEDS_MAX, |c| c.limits.embeds_max as usize)
            .clamp(1, EMBEDS_MAX);
        {
            let mut state = self.state();
            let thread = state.threads.get_mut(&conv).ok_or_else(closed)?;
            let embeds = &mut thread.compose.attached_embeds;
            embeds.retain(|existing| existing.urn != valid.urn);
            embeds.push(valid);
            if embeds.len() > max {
                let extra = embeds.len() - max;
                embeds.drain(..extra);
            }
        }
        self.publish_compose(conv);
        Ok(())
    }

    pub(crate) fn compose_remove_embed(&self, conv: ConvId, urn: String) -> Result<(), RpcError> {
        {
            let mut state = self.state();
            let thread = state.threads.get_mut(&conv).ok_or_else(closed)?;
            thread.compose.attached_embeds.retain(|e| e.urn != urn);
        }
        self.publish_compose(conv);
        Ok(())
    }

    pub(crate) fn compose_dismiss_link(&self, conv: ConvId, url: String) -> Result<(), RpcError> {
        {
            let mut state = self.state();
            let thread = state.threads.get_mut(&conv).ok_or_else(closed)?;
            thread.compose.dismissed_links.insert(url.clone());
            thread.compose.links.retain(|link| link.url != url);
        }
        self.publish_compose(conv);
        Ok(())
    }
}

impl Compose {
    pub(crate) fn embeds(&self, limit: usize) -> Vec<Embed> {
        let cap = limit.clamp(1, EMBEDS_MAX);
        let mut out: Vec<Embed> = Vec::new();
        for embed in self
            .attached_embeds
            .iter()
            .chain(self.links.iter().filter_map(|link| link.embed.as_ref()))
        {
            if out.len() >= cap {
                break;
            }
            if !out.iter().any(|existing| existing.urn == embed.urn) {
                out.push(embed.clone());
            }
        }
        out
    }
}
