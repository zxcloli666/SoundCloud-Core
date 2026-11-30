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

## Binary frames (reserved)

Not built yet. Binary frames will carry hot streams (FFT, meters) only while a client subscribes to them. Layout: one byte stream id, then the stream's own payload; ids are given in the subscribe answer. Text frames stay JSON.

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
