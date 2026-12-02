# RPC wire

How a client (the desktop UI, later the tray popover, an SDK or the mobile FFI) talks to `sc-app`. `sc-rpc` holds the router, the wire types and the TypeScript schema; the transport (`scd-http` on desktop, UniFFI on mobile) only moves bytes. Auth is the transport's job: by the time a request reaches the router it is trusted.

## Names

- A method is `module.action`: lowercase segments of `a-z0-9_`, at least two, joined by dots. `app.info`, `window.set_fullscreen`.
- A slice key follows the same rule: `player.now`, `settings.audio`.
- A family is a prefix that ends with `:`: `track:`, `user:`. Its members are `<prefix><id>`: `track:soundcloud:tracks:123`.
- An event name follows the method rule: `chat.typing`.
- Slices, families and events share one namespace; every name is registered once.
- JSON fields are the Rust names as they are, snake_case.

## Calls

```
POST /rpc/<method>
content-type: application/json

<args>
```

- The body is the method's args. A method without args takes `null`; an empty body means `null`.
- Success: `200` with the method's output as JSON (`null` for none).
- Failure: an error status with `RpcError` as the body: `{ "code": "...", "message": "..." }`. Clients branch on `code`, never on the status or the message.

| Code | Meaning | HTTP status |
|---|---|---|
| `unknown_method` | no such method | 404 |
| `bad_args` | the body does not match the args type | 400 |
| `internal` | the output did not serialize | 500 |
| anything else | the module's own error (`port`, `bad_url`, ...) | 422 |

## Push channel

`GET /ws`, one WebSocket per client. Text frames carry one JSON message each, tagged by `type`.

Client to server:

```json
{ "type": "subscribe", "keys": ["player.now", "track:", "chat.typing"] }
{ "type": "unsubscribe", "keys": ["track:"] }
```

A key is a slice key, a family prefix (all of its members) or an event name.

Server to client:

```json
{ "type": "snapshot", "keys": ["player.now", "track:"], "slices": [{ "key": "player.now", "version": 41, "value": {} }] }
{ "type": "slice", "key": "track:soundcloud:tracks:1", "version": 42, "value": {} }
{ "type": "event", "name": "chat.typing", "payload": {} }
```

- `snapshot` answers every `subscribe`. It is the whole truth for its `keys`: a key or family member it does not list has no value, drop it.
- `slice` is a change. `value: null` means the slice or the family member is gone.
- `version` is one counter for the whole store, so per key it only grows. A client keeps the version next to the value and drops a `slice` that is not newer. The server already skips changes the last snapshot covered.
- `event` is fire and forget. It is not stored and not replayed.
- A client that falls behind the bus gets a fresh `snapshot` of all its keys instead of the changes it missed. Events missed while behind are lost.

## Routes

Plain GET URLs for media elements (`<img src>`, `<video src>`) and files. A module registers a route under its own prefix and serves everything below it:

```rust
app.route("video", serve_video);

async fn serve_video(app: App, request: Request) -> Response {
    let path = app.state::<Videos>().path_of(&request.path);
    Response::file(&path, "video/mp4", request.header("range")).await
}
```

```
GET /m/<prefix>/<path>?<query>
```

- `<prefix>` is one name segment (`a-z0-9_`, starts with a letter), registered once.
- `Request.path` is the rest after `/m/<prefix>/`, percent-decoded; `Request.query` is the raw query string; `Request.headers` are the request headers without `cookie`.
- `Response` has a status, headers and a body: whole bytes or a stream of chunks. `Response::file` serves a file with `Range`; `Span::of` plus `Response::span` do the same for a module's own source (a video that is still downloading).
- Range: one `bytes=a-b`, `bytes=a-` or `bytes=-n` gives `206` with `Content-Range`; a start past the end gives `416` with `Content-Range: bytes */<len>`; several ranges or a broken header give the whole body with `200`. Every ranged answer has `Accept-Ranges: bytes` and `Content-Length`.
- An unknown prefix is `404`; a path with a `..` segment is `400` and never reaches the module.
- Auth is the transport's job, as for `/rpc`: the desktop server wants the session cookie and the Host/Origin guard, and adds `X-Content-Type-Options: nosniff` and a sandbox CSP to every route answer.

| Prefix | Module | Serves |
|---|---|---|
| `img` | `sc-net` | images fetched through the edge and kept in `<data_dir>/images`; path is `base64(json [url, upstream...])` |
| `asset` | `sc-net` | the asset proxy, cached in `<cache_dir>/assets`; same path format |

## Binary frames

Hot streams (the spectrum, meters) are not slices: a frame is dropped when nobody listens and never stored. A module registers one with `Builder::stream("player.spectrum")`, publishes `Bytes` into it and reads `Stream::listening()` or `Stream::listeners()` (a `watch` of the listener count) to compute only while someone listens. A transport opens one `App::listen(scope, name)` per client and stream; the `Listener` counts as a listener until it is dropped. A slow client skips frames.

Names share the namespace with slices, families, events and routes; a stream is shared with `Builder::share` like the others.

The wire, for the transport (`scd-http`), is on the same `/ws`:

```json
{ "type": "listen", "streams": ["player.spectrum"] }
{ "type": "unlisten", "streams": ["player.spectrum"] }
{ "type": "streams", "ids": { "player.spectrum": 1 } }
```

- `listen` and `unlisten` come from the client, `streams` is the server answer to a `listen` with the id of every stream it opened; a name the scope does not allow or that does not exist is left out. The transport gives each client its own ids, `1` to `255`, and keeps the `Listener` while the id lives.
- A binary frame is one byte, the stream id, then the payload exactly as the module published it. Text frames stay JSON.
- Closing the socket drops every listener of the client.

| Stream | Module | Payload |
|---|---|---|
| `player.spectrum` | `sc-player` | 64 `f32` little endian (256 bytes): magnitudes of log spaced bands from 50 Hz to the Nyquist frequency, about 30 frames a second while sound plays, one frame of zeros when it goes silent |

## TypeScript

Every method registers its args and output types, every slice, family and event its value type. `Router::typescript` renders one module with all reachable types plus four maps:

```ts
export type Methods = { "app.info": { args: null, out: AppInfo }; ... };
export type Slices = { "player.now": Now; ... };
export type Families = { "track:": Track; ... };
export type Events = { "chat.typing": Typing; ... };
```

The app writes it with `App::write_typescript(dir)` as `<dir>/rpc.ts`. For the built-in module of `sc-app`:

```sh
SC_TS_OUT=/path/to/dir cargo test -p sc-app --test export_ts
```

The desktop host does the same with its full module set. Two Rust types that render to the same TypeScript name stop the export with a panic; rename one.
