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
