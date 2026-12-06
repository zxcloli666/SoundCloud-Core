# sc-app

App kit of the SoundCloud apps: a module registers slices, families, events, methods, routes and streams on a `Builder`; the built `App` dispatches rpc, serves GET routes, feeds the push channel and lets a transport listen to streams. The wire is in [docs/rpc.md](../../docs/rpc.md).

## Streams

A stream carries binary frames that are worth computing only while a client takes them: spectrum bins, level meters. No audio words live in this crate.

```rust
let spectrum = builder.stream("player.spectrum");
builder.share("player.spectrum");

let mut count = spectrum.listeners();
count.wait_for(|listeners| *listeners > 0).await?;
spectrum.publish(frame);

let mut listener = app.listen(Scope::Main, "player.spectrum").unwrap();
while let Some(frame) = listener.next().await { /* send */ }
```

| | |
|---|---|
| `Builder::stream(name)` | registers the name (a dotted name, taken once across slices, families, events, routes and streams) and returns the `Stream` |
| `Stream::listening()` `listeners()` | any listener now, or a `watch` of the count to wait for the first one and for the last one to leave |
| `Stream::publish(Bytes)` | drops the frame when nobody listens; a listener that lags skips frames |
| `App::listen(scope, name)` | a `Listener`, `None` for an unknown name or a name the scope may not see; dropping it lowers the count |

What a transport must do for a client:

- on `{ "type": "listen", "streams": [...] }` call `app.listen` for each name and answer `{ "type": "streams", "ids": { name: id } }` with a per client id `1` to `255`;
- send every frame of a listener as one binary WebSocket message: the id byte, then the frame;
- drop the `Listener` on `unlisten` and when the socket closes.

The frame of each stream is described by the module that publishes it, see the table in the rpc doc.

## Surfaces and drawing

`sc-app` tracks which UI surfaces are currently visible so the app can play audio without doing drawing work when nothing is on screen (phone screen off or backgrounded, desktop window hidden or minimized to tray).

### API

| | |
|---|---|
| `App::set_surface(id, visible)` | sets native visibility for a named surface (`"main"`, `"popover"`, `"tray-menu"`, `"app"`) |
| `App::drop_surface(id)` | removes a surface when its window or host lifecycle ends |
| `App::set_page_surface(id, conn_id, visible)` | records a WebSocket client's `document.visibilityState` for surface `id` |
| `App::drop_page_surface(id, conn_id)` | removes a WebSocket client's visibility entry on disconnect |
| `App::native_surface(id)` | returns the last native visibility reported for `id`, if any |
| `App::drawing()` | `true` when at least one surface is visible (defaults to `true` before any surface is registered) |
| `App::watch_drawing()` | `watch::Receiver<bool>` firing only on `drawing()` transitions |
| `App::watch_surfaces()` | `watch::Receiver<u64>` bumping on any native or page surface change |
| `Feed::set_paused(paused)` | drops the live bus subscription while paused, buffers events, and returns one coalesced `resync` snapshot on unpause |
| `Bus::subscribe_events()` | subscribes only to emitted `EventMsg` values without waking on slice updates |
| `Slice::set_if_changed(value)` | writes and broadcasts only when the new value differs from the current one |

A surface is visible only when both its native state (when reported) and at least one page connection on that surface (when connected) say visible. Keep `window.state` separate: it describes only the main window (focus, fullscreen, read marks, focus refetch) and does not become `true` because a popover or overlay is visible.

### Who calls it

- **Mobile shell**: calls `app.set_surface("app", false)` on screen off / background and `app.set_surface("app", true)` on foreground.
- **Desktop shell**: calls `set_surface` for `"main"`, `"popover"`, and `"tray-menu"` from native show/hide/minimize/dismiss events, and `drop_surface` when a window is destroyed.
- **WebSocket transport**: calls `set_page_surface` / `drop_page_surface` on client `visibility` messages and disconnect, pauses `Feed` and binary stream listeners for hidden clients, and reconciles with one snapshot on unpause.

### What stops while `drawing()` is `false`

- `player.clock` periodic slice writes (in-memory clock stays exact and flushes once on show)
- `player.spectrum` frames and the FFT thread (stopped when no visible listener remains)
- `sc-palette` cover fetches, decodes, and publishes
- `sc-lyrics` fetches, timers, and `lyrics.*` slice writes (except the Discord line watch when enabled)
- `sc-video` sync wakeups, reconcile, and `video.*` slice publishes (current-track video download and next-track prefetch keep running so the clip is ready on show)
- `scrobble.live` slice writes
- `sc-pay` 60 s heartbeat republish and offer-countdown wakeups
- `sc-cache` periodic audio and image maintenance loops (runs once on show if due)
- host `ui_*` projections and per-connection hidden WS text/binary delivery

### What never stops

Audio output, decode, crossfade, gapless and silence skip, queue advance, audio preload, wave top-up, sleep timer, scrobble submissions, offline cache writes, history and taste events, EQ/FX, rooms, media keys and media session metadata, hotkeys, tray icon actions, and Discord presence when enabled.
