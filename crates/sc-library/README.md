# sc-library

Server-state and discovery hub over `sc-api`, `sc-auth`, `sc-player`, `sc-cache`, `sc-settings`, `sc-notify`, and `sc-i18n`: normalized entity families, paged/refreshable list queries with GC and sync probing, optimistic reactions (likes, superlikes, dislikes, follows, comment likes, moments), playlist and track edits, uploads, collection/track/cover exports, blocked artists and keyword filters, search/home/waves/stations/discover catalogs, and new-release alerts. Does not play audio (`sc-player`/`sc-audio`), scan local disks (`sc-local`), fetch lyrics (`sc-lyrics`), or extract cover palettes (`sc-palette`).

## Wire it

- Needs: `sc-api`, `sc-app`, `sc-auth`, `sc-cache`, `sc-i18n`, `sc-model`, `sc-net`, `sc-notify`, `sc-player`, `sc-rpc`, `sc-settings`, `sc-store`.
- Ports:
  - Optional `sc_notify::Notifier` (`crates/sc-notify/src/notifier.rs`) in `Deps::notifier` (defaults to `NoopNotifier`).
  - Consumes `sc_app::FilePicker` (`crates/sc-app/src/picker.rs`) via `app.ports().picker` for export, save, and upload picker RPCs.
- Module order: register after `sc-store`, `sc-api`, `sc-auth`, `sc-settings`, `sc-cache`, and `sc_player::bind`; register before `sc-lyrics`, `sc-import`, and `sc-chat-app`.

```rust
let library = sc_library::register(&mut builder, sc_library::Deps {
    store: store.clone(),
    api: api.clone(),
    auth: auth.clone(),
    player: player.clone(),
    settings: settings.clone(),
    cache: cache.clone(),
    timing: sc_library::Timing::default(),
    notifier: Some(notifier.clone()),
})?;
```

## Owns

- Slices (9): `library.uploads`, `library.upload_draft`, `library.export`, `library.counts`, `library.blocked`, `library.sync`, `library.owned`, `library.search`, `library.home`.
- Families (15): `track:`, `user:`, `playlist:`, `history:`, `user_extra:`, `comment:`, `rating:`, `catalog_artist:`, `catalog_album:`, `list:`, `reaction:`, `comment_like:`, `moments:`, `cover_change:`, `upload:`.
- Events (3): `library.notice`, `library.releases`, `library.releases_open`.
- RPC methods (83):
  - Lists, filters & reactions (27): `library.open`, `library.close`, `library.more`, `library.refresh`, `library.play`, `library.queue`, `library.clear_history`, `library.block`, `library.unblock`, `library.sync_retry`, `library.like`, `library.superlike`, `library.move_superlike`, `library.quota`, `library.dislike`, `library.undo_dislike`, `library.set_disliked`, `library.follow`, `library.like_playlist`, `library.check`, `library.order`, `library.reset_order`, `library.comment_likes_read`, `library.like_comment`, `library.moments_read`, `library.react`, `library.reaction_values`.
  - Playlist, track & comment edits (25): `library.playlist_create`, `library.playlist_add`, `library.playlist_remove`, `library.playlist_order`, `library.playlist_move_track`, `library.playlist_drop_copies`, `library.playlist_arrange`, `library.playlist_save_sort`, `library.playlist_undo`, `library.playlist_duplicates`, `library.playlist_details`, `library.playlist_sharing`, `library.playlist_delete`, `library.cover_send`, `library.cover_retry`, `library.cover_drop`, `library.track_details`, `library.track_sharing`, `library.track_delete`, `library.tags_parse`, `library.tags_split`, `library.comment_post`, `library.comment_delete`, `library.comment_undo_delete`, `library.aura_set`.
  - Export & upload (12): `library.export_pick`, `library.export_cancel`, `library.save_track_pick` (falls back to `sc-cache`'s offline index when a track is not in online entities), `library.save_cover_pick` (same offline fallback), `library.upload_audio_pick`, `library.upload_artwork_pick`, `library.upload_artwork_drop`, `library.upload_draft_drop`, `library.upload_start`, `library.upload_cancel`, `library.upload_retry`, `library.upload_reset`.
  - Search & discovery (19): `library.type`, `library.search_remember`, `library.search_forget`, `library.search_clear`, `library.search_prefs`, `library.search_from`, `library.resolve`, `library.filter`, `library.play_cluster`, `library.home_station`, `library.play_station`, `library.play_featured`, `library.random`, `library.genre_aura`, `library.genres`, `library.play_album`, `library.play_genre_shelf`, `library.moment_leave`, `library.moment_listen_full`.
- Store docs (all v1): `blocked`, `search`, `home`, `releases_seen`.
- Legacy imports: one-time imports of `sc-blocked-artists.json`, `sc-search-history.json`, `sc-search-prefs.json`, `sc-releases-seen.json`, and `homeStation` from `sc-settings.json`.
- Texts: `library` namespace in `sc-i18n`.
- No streams or routes.

## Runs on its own

- Event-driven loops (`listen::start`): `bus_loop`, `auth_loop`, `api_loop`, `taste_loop`, `window_loop`.
- `sweep_loop`: sweeps idle queries and dead entities every 60 s (`gc = 180 s`, `idle_cap = 64`).
- `status::poll_loop`: polls `/me/sync` every 30 s (also woken 6 s after writes).
- `watch_releases` (when signed in, premium, and `release_notifications` enabled): first check after 60 s, then every 30 min.
- On-demand timers: query probes (10 s..60 s up to 15 min), cover-change poll (4 s..60 s up to 10 min), upload delivery probe (15 s up to 10 min), vibe search poll (2.5 s), search/discover debounces (350 ms / 220 ms), order/aura debounces (600 ms / 500 ms), a 30 s user guard after a follow (refetched follower counts that lag behind the write are ignored), and 5 s comment-delete undo window. Offline save fallback runs on demand only (no new timer).

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no OS-specific `cfg` guards. Mobile passes `notifier: None` (or a mobile `Notifier`) and implements `FilePicker` if export/upload/save-pick RPCs are exposed.

## Test

```sh
cargo test -p sc-library
```
