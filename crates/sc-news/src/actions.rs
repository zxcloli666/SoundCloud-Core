use std::collections::HashSet;

use sc_app::{App, Event};
use serde_json::{Value, json};

use crate::catalog::{
    NewsActionDef, NewsActionPayload, NewsChatTarget, NewsPlayMedia, NewsRoomTarget,
    NewsRouteTarget, NewsStationTarget, NewsThemeMode,
};
use crate::model::{NewsActResult, NewsNavigate, NewsSettingsPlace};

const KNOWN_METHODS: &[&str] = &[
    "opener.offer",
    "voice.patch",
    "chat.show",
    "themes.refresh",
    "themes.try_start",
    "themes.install",
    "pay.open",
    "chat.public_open",
    "chat.open",
    "rooms.join",
    "rooms.join_open",
    "rooms.open_list",
    "library.play",
    "library.play_station",
];

pub fn capture_methods(app: &App) -> HashSet<String> {
    KNOWN_METHODS
        .iter()
        .filter(|&&method| app.has_method(method))
        .map(|&method| method.to_owned())
        .collect()
}

pub fn action_available(
    action: &NewsActionDef,
    methods: &HashSet<String>,
    logged_in: bool,
) -> bool {
    match &action.payload {
        NewsActionPayload::Link { .. } => methods.contains("opener.offer"),
        NewsActionPayload::Route(target) => match target {
            NewsRouteTarget::Page { .. } => true,
            NewsRouteTarget::Setting { category, .. } => match category {
                NewsSettingsPlace::Voice => methods.contains("voice.patch"),
                NewsSettingsPlace::Chats => methods.contains("chat.show"),
                _ => true,
            },
            NewsRouteTarget::Theme { mode, .. } => {
                methods.contains("themes.refresh")
                    && match mode {
                        NewsThemeMode::View => true,
                        NewsThemeMode::Try => methods.contains("themes.try_start"),
                        NewsThemeMode::Install => methods.contains("themes.install"),
                    }
            }
            NewsRouteTarget::Star { .. } => logged_in && methods.contains("pay.open"),
            NewsRouteTarget::Chat(NewsChatTarget::News) => true,
            NewsRouteTarget::Chat(NewsChatTarget::Public) => {
                logged_in && methods.contains("chat.public_open")
            }
            NewsRouteTarget::Chat(NewsChatTarget::Conv(_)) => {
                logged_in && methods.contains("chat.open")
            }
            NewsRouteTarget::Room(NewsRoomTarget::Code(_)) => {
                logged_in && methods.contains("rooms.join")
            }
            NewsRouteTarget::Room(NewsRoomTarget::HostId(_)) => {
                logged_in && methods.contains("rooms.join_open")
            }
            NewsRouteTarget::Room(NewsRoomTarget::OpenList) => {
                logged_in && methods.contains("rooms.open_list")
            }
        },
        NewsActionPayload::Play(media) => {
            if !logged_in {
                return false;
            }
            match media {
                NewsPlayMedia::Station {
                    station: NewsStationTarget::Cluster(_),
                } => methods.contains("library.play_station"),
                _ => methods.contains("library.play"),
            }
        }
    }
}

pub async fn execute_action(
    app: &App,
    navigate: &Event<NewsNavigate>,
    action: &NewsActionDef,
) -> NewsActResult {
    match run(app, navigate, &action.payload).await {
        Ok(()) => NewsActResult {
            ok: true,
            error: None,
        },
        Err(error) => NewsActResult {
            ok: false,
            error: Some(error),
        },
    }
}

async fn run(
    app: &App,
    navigate: &Event<NewsNavigate>,
    payload: &NewsActionPayload,
) -> Result<(), String> {
    match payload {
        NewsActionPayload::Link { url } => {
            dispatch(app, "opener.offer", json!({ "url": url })).await?;
            Ok(())
        }
        NewsActionPayload::Route(target) => run_route(app, navigate, target).await,
        NewsActionPayload::Play(media) => run_play(app, media).await,
    }
}

async fn run_route(
    app: &App,
    navigate: &Event<NewsNavigate>,
    target: &NewsRouteTarget,
) -> Result<(), String> {
    match target {
        NewsRouteTarget::Page { page, param } => {
            navigate.emit(&NewsNavigate::Page {
                page: *page,
                id: param.clone(),
            });
            Ok(())
        }
        NewsRouteTarget::Setting { category, focus } => {
            navigate.emit(&NewsNavigate::Setting {
                category: *category,
                focus: focus.clone(),
            });
            Ok(())
        }
        NewsRouteTarget::Theme { theme_id, mode } => {
            match mode {
                NewsThemeMode::View => {
                    dispatch(app, "themes.refresh", json!({ "manual": false })).await?;
                }
                NewsThemeMode::Try => {
                    dispatch(app, "themes.try_start", json!({ "id": theme_id })).await?;
                }
                NewsThemeMode::Install => {
                    dispatch(app, "themes.install", json!({ "id": theme_id })).await?;
                }
            }
            navigate.emit(&NewsNavigate::Theme {
                theme_id: theme_id.clone(),
            });
            Ok(())
        }
        NewsRouteTarget::Star {
            intent,
            plan,
            offer_id,
        } => {
            dispatch(
                app,
                "pay.open",
                json!({ "intent": intent, "plan": plan, "offer_id": offer_id }),
            )
            .await?;
            navigate.emit(&NewsNavigate::Star);
            Ok(())
        }
        NewsRouteTarget::Chat(chat) => match chat {
            NewsChatTarget::News => {
                navigate.emit(&NewsNavigate::NewsChat);
                Ok(())
            }
            NewsChatTarget::Public => {
                let value = dispatch(app, "chat.public_open", Value::Null).await?;
                let conv_id = value
                    .as_str()
                    .ok_or_else(|| "chat.public_open did not return a conversation id".to_owned())?
                    .to_owned();
                navigate.emit(&NewsNavigate::Chat { conv_id });
                Ok(())
            }
            NewsChatTarget::Conv(id) => {
                dispatch(app, "chat.open", json!({ "conv": id })).await?;
                navigate.emit(&NewsNavigate::Chat {
                    conv_id: id.clone(),
                });
                Ok(())
            }
        },
        NewsRouteTarget::Room(room) => match room {
            NewsRoomTarget::Code(code) => {
                dispatch(app, "rooms.join", json!({ "code": code })).await?;
                navigate.emit(&NewsNavigate::Room);
                Ok(())
            }
            NewsRoomTarget::HostId(host_id) => {
                dispatch(app, "rooms.join_open", json!({ "host_id": host_id })).await?;
                navigate.emit(&NewsNavigate::Room);
                Ok(())
            }
            NewsRoomTarget::OpenList => {
                dispatch(app, "rooms.open_list", Value::Null).await?;
                navigate.emit(&NewsNavigate::RoomsOpen);
                Ok(())
            }
        },
    }
}

async fn run_play(app: &App, media: &NewsPlayMedia) -> Result<(), String> {
    let out = match media {
        NewsPlayMedia::Track { urn } => {
            dispatch(
                app,
                "library.play",
                json!({ "key": { "list": "track", "urn": urn }, "start": null, "shuffle": false }),
            )
            .await?
        }
        NewsPlayMedia::Playlist { urn, shuffle } => {
            dispatch(
                app,
                "library.play",
                json!({ "key": { "list": "playlist_tracks", "urn": urn }, "start": null, "shuffle": shuffle }),
            )
            .await?
        }
        NewsPlayMedia::Album { album_id, shuffle } => {
            dispatch(
                app,
                "library.play",
                json!({ "key": { "list": "album", "id": album_id }, "start": null, "shuffle": shuffle }),
            )
            .await?
        }
        NewsPlayMedia::Station { station } => match station {
            NewsStationTarget::Home => {
                dispatch(
                    app,
                    "library.play",
                    json!({ "key": { "list": "home_wave" }, "start": null, "shuffle": false }),
                )
                .await?
            }
            NewsStationTarget::Cluster(cluster) => {
                dispatch(app, "library.play_station", json!({ "station": cluster })).await?
            }
            NewsStationTarget::SimilarUrn(urn) => {
                dispatch(
                    app,
                    "library.play",
                    json!({ "key": { "list": "similar_wave", "urn": urn }, "start": null, "shuffle": false }),
                )
                .await?
            }
            NewsStationTarget::ArtistId(id) => {
                dispatch(
                    app,
                    "library.play",
                    json!({ "key": { "list": "artist_wave", "id": id }, "start": null, "shuffle": false }),
                )
                .await?
            }
        },
    };
    if out == Value::Bool(false) {
        return Err("playback could not start".to_owned());
    }
    Ok(())
}

async fn dispatch(app: &App, method: &str, args: Value) -> Result<Value, String> {
    app.dispatch(method, args).await.map_err(|err| err.message)
}
