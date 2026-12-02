use std::collections::{HashMap, HashSet};

use sc_i18n::{Lang, text};

use crate::actions::action_available;
use crate::cache::{NEWS_MEDIA_URL_PREFIX, media_file_name};
use crate::catalog::{NewsActionDef, NewsIndex, NewsKind, RawNewsItem};
use crate::markdown::{parse_markdown, plain_snippet};
use crate::model::{
    NewsAction, NewsAnnouncement, NewsAnnouncementSlice, NewsBanner, NewsBannerSlice,
    NewsChannelSlice, NewsFeedSlice, NewsMedia, NewsMessage, NewsPreview, NewsStatus,
};
use crate::store::NewsDoc;
use crate::target::{
    TargetContext, is_read, matches_item, next_window_boundary, pick_localized, pick_text,
    priority_order,
};

const PREFETCH_CHAT_LIMIT: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingMedia {
    pub rev: String,
    pub item_id: String,
    pub path: String,
    pub sha256: String,
    pub file_name: String,
}

pub struct RenderedViews {
    pub channel: NewsChannelSlice,
    pub feed: NewsFeedSlice,
    pub announcement: NewsAnnouncementSlice,
    pub banner: NewsBannerSlice,
    pub active_actions: HashMap<String, Vec<NewsActionDef>>,
    pub next_boundary_ms: Option<u64>,
    pub pending_media: Vec<PendingMedia>,
}

pub fn latch_candidates(index: &NewsIndex, ctx: &TargetContext, doc: &NewsDoc) -> Vec<String> {
    index
        .items
        .iter()
        .filter(|item| item.kind == NewsKind::Announce)
        .filter(|item| !doc.seen_announcements.iter().any(|id| id == &item.id))
        .filter(|item| !doc.dismissed.iter().any(|id| id == &item.id))
        .filter(|item| matches_item(item, ctx))
        .map(|item| item.id.clone())
        .collect()
}

pub fn render(
    index: Option<&NewsIndex>,
    ctx: &TargetContext,
    doc: &NewsDoc,
    latched: &HashSet<String>,
    cached_media: &HashSet<String>,
    methods: &HashSet<String>,
    status: NewsStatus,
) -> RenderedViews {
    let items: &[RawNewsItem] = index.map_or(&[], |idx| idx.items.as_slice());
    let next_boundary_ms = next_window_boundary(items, ctx.now_unix_ms);

    let mut feed_raw: Vec<&RawNewsItem> = items
        .iter()
        .filter(|item| {
            item.kind == NewsKind::Chat
                || (matches!(item.kind, NewsKind::Announce | NewsKind::Banner) && item.also_in_chat)
        })
        .filter(|item| matches_item(item, ctx))
        .collect();
    feed_raw.sort_by(|a, b| {
        a.published_at_ms
            .cmp(&b.published_at_ms)
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut announce_raw: Vec<&RawNewsItem> = items
        .iter()
        .filter(|item| item.kind == NewsKind::Announce)
        .filter(|item| latched.contains(&item.id))
        .filter(|item| !doc.dismissed.iter().any(|id| id == &item.id))
        .filter(|item| matches_item(item, ctx))
        .collect();
    announce_raw.sort_by(priority_order);

    let mut banner_raw: Vec<&RawNewsItem> = items
        .iter()
        .filter(|item| item.kind == NewsKind::Banner)
        .filter(|item| {
            !item.style.dismissible
                || !doc
                    .banner_dismissed
                    .iter()
                    .any(|d| d.id == item.id && d.hash == item.hash)
        })
        .filter(|item| matches_item(item, ctx))
        .collect();
    banner_raw.sort_by(priority_order);

    let mut active_actions: HashMap<String, Vec<NewsActionDef>> = HashMap::new();
    let mut feed_messages = Vec::with_capacity(feed_raw.len());
    let mut unread = 0u32;
    let mut first_unread_id = None;

    for item in &feed_raw {
        let loc = pick_text(item, ctx.lang).unwrap();
        let body = loc.body.as_deref().map(parse_markdown).unwrap_or_default();
        let media = build_media(item, ctx.lang, cached_media);
        let (actions, defs) = build_actions(item, ctx.lang, methods, ctx.logged_in);
        active_actions.entry(item.id.clone()).or_insert(defs);
        let read = is_read(item, doc);
        if !read {
            unread += 1;
            if first_unread_id.is_none() {
                first_unread_id = Some(item.id.clone());
            }
        }
        feed_messages.push(NewsMessage {
            id: item.id.clone(),
            published_at: item.published_at_ms,
            title: loc.title.clone(),
            summary: loc.summary.clone(),
            badge: loc.badge.clone(),
            body,
            media,
            actions,
            accent: item.style.accent.clone(),
            tone: item.style.tone,
            read,
        });
    }

    let last = feed_messages.last().map(|msg| NewsPreview {
        id: msg.id.clone(),
        title: msg.title.clone(),
        snippet: plain_snippet(msg.summary.as_deref(), &msg.body),
        published_at: msg.published_at,
    });

    let announcement_raw = announce_raw.first().copied();
    let announcement_item = announcement_raw.map(|item| {
        let loc = pick_text(item, ctx.lang).unwrap();
        let body = loc.body.as_deref().map(parse_markdown).unwrap_or_default();
        let media = build_media(item, ctx.lang, cached_media);
        let (actions, defs) = build_actions(item, ctx.lang, methods, ctx.logged_in);
        active_actions.entry(item.id.clone()).or_insert(defs);
        NewsAnnouncement {
            id: item.id.clone(),
            published_at: item.published_at_ms,
            title: loc.title.clone(),
            summary: loc.summary.clone(),
            badge: loc.badge.clone(),
            body,
            media,
            actions,
            accent: item.style.accent.clone(),
            tone: item.style.tone,
        }
    });

    let banner_item = banner_raw.first().copied().map(|item| {
        let loc = pick_text(item, ctx.lang).unwrap();
        let body = loc.body.as_deref().map(parse_markdown).unwrap_or_default();
        let (mut actions, defs) = build_actions(item, ctx.lang, methods, ctx.logged_in);
        active_actions.entry(item.id.clone()).or_insert(defs);
        NewsBanner {
            id: item.id.clone(),
            title: loc.title.clone(),
            summary: loc.summary.clone(),
            body,
            action: actions.drain(..).next(),
            accent: item.style.accent.clone(),
            tone: item.style.tone,
            dismissible: item.style.dismissible,
        }
    });

    let pending_media = collect_pending_media(announcement_raw, &feed_raw, cached_media);

    RenderedViews {
        channel: NewsChannelSlice {
            title: text(ctx.lang, "news.channel_title"),
            unread,
            total: feed_messages.len() as u32,
            last,
            status,
            checked_at: doc.checked_at,
        },
        feed: NewsFeedSlice {
            items: feed_messages,
            first_unread_id,
        },
        announcement: NewsAnnouncementSlice {
            item: announcement_item,
        },
        banner: NewsBannerSlice { item: banner_item },
        active_actions,
        next_boundary_ms,
        pending_media,
    }
}

fn build_media(item: &RawNewsItem, lang: Lang, cached_media: &HashSet<String>) -> Vec<NewsMedia> {
    item.media
        .iter()
        .map(|m| {
            let url = media_file_name(&m.sha256, &m.path)
                .filter(|name| cached_media.contains(name))
                .map(|name| format!("{NEWS_MEDIA_URL_PREFIX}{name}"));
            let alt = m
                .alt
                .as_ref()
                .and_then(|map| pick_localized(map, lang))
                .map(str::to_owned);
            NewsMedia {
                sha256: m.sha256.clone(),
                role: m.role,
                url,
                width: m.width,
                height: m.height,
                alt,
            }
        })
        .collect()
}

fn build_actions(
    item: &RawNewsItem,
    lang: Lang,
    methods: &HashSet<String>,
    logged_in: bool,
) -> (Vec<NewsAction>, Vec<NewsActionDef>) {
    let mut rendered = Vec::new();
    let mut defs = Vec::new();
    for def in &item.actions {
        if !action_available(def, methods, logged_in) {
            tracing::debug!(
                item = %item.id,
                action = %def.id,
                "[News] omitting unavailable action button"
            );
            continue;
        }
        let Some(label) = pick_localized(&def.label, lang) else {
            continue;
        };
        rendered.push(NewsAction {
            id: def.id.clone(),
            label: label.to_owned(),
            style: def.style,
            kind: def.kind(),
        });
        defs.push(def.clone());
    }
    (rendered, defs)
}

fn collect_pending_media(
    announcement: Option<&RawNewsItem>,
    feed: &[&RawNewsItem],
    cached_media: &HashSet<String>,
) -> Vec<PendingMedia> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut push_item = |item: &RawNewsItem| {
        for media in &item.media {
            let Some(file_name) = media_file_name(&media.sha256, &media.path) else {
                continue;
            };
            if cached_media.contains(&file_name) || !seen.insert(file_name.clone()) {
                continue;
            }
            out.push(PendingMedia {
                rev: item.rev.clone(),
                item_id: item.id.clone(),
                path: media.path.clone(),
                sha256: media.sha256.clone(),
                file_name,
            });
        }
    };
    if let Some(item) = announcement {
        push_item(item);
    }
    for item in feed.iter().rev().take(PREFETCH_CHAT_LIMIT) {
        push_item(item);
    }
    out
}
