# Socket Contract

Socket.IO endpoint is the API/socket server: same origin as the HTTP API in the default deployment, or the configured `socketUrl`/`apiBaseUrl` in a split deployment.

## Connection/auth
- Transport uses browser cookies (`withCredentials: true`); the Socket.IO handshake runs through Express session middleware.
- Unauthenticated connections are rejected (`UNAUTHORIZED`).
- On connect, the server re-reads the user from SQLite. Disabled, pending, or rejected accounts are disconnected and any live point is removed.
- Rooms:
  - `user:<id>` — personal room for every authenticated user (used for `selected` delivery).
  - `aud:all_authenticated` — all authenticated viewers.
  - `aud:campus` — same broad campus audience as `all_authenticated` (kept for compatibility).
  - `aud:students` — student audience room.
  - `aud:teachers` — teacher/admin audience room.
  - `admin` — admins.
  - `marker:<id>` — marker room (joined explicitly).
- There is intentionally **no** shared `aud:selected` room.

## Server -> client events
| Event | Payload | Audience/notes |
|---|---|---|
| `location:snapshot` | `items[]` | Sent to the connecting socket; filtered by `listVisible(viewer)`. |
| `location:updated` | `{ userId, displayName, role, audience, latitude, longitude, accuracy, recordedAt, expiresAt }` | Emitted to `aud:<prefs.audience>` for broad audiences. For `selected`, emitted only to each chosen viewer's `user:<id>` room. No broadcast when sharing is off. |
| `location:removed` | `{ userId, reason? }` | Emitted globally for stop/pause/expiry/stale/admin-disable/session invalidation. Clients remove that user's marker. |
| `marker:created` | marker item | Broadcast on REST create. |
| `marker:updated` | marker item | Broadcast on REST update. |
| `marker:deleted` | `{ id }` | Broadcast on REST delete. |

## Client -> server events (ack callback supported)
| Event | Payload | Ack/result | Notes |
|---|---|---|---|
| `snapshot:request` | - | `{ ok, items }` | Returns audience-filtered visible live points. |
| `location:status` | - | `{ ok, sharing, paused, audience, selectedUserIds, location }` | Current user sharing state. |
| `location:update` | `{ latitude, longitude, accuracy? }` | `{ ok }` / `{ ok:true, throttled:true }` / `{ ok:false, error, code }` | Requires sharing enabled, active/approved account, valid coords; server enforces prefs/expiry and a 1 update/second throttle. |
| `location:pause` | - | `{ ok, prefs }` | Keeps the audience, removes the live point, emits `location:removed`. |
| `location:resume` | `{ audience?, expiresAt?, durationMinutes?, selectedUserIds? }` | `{ ok, prefs }` | Re-enables sharing prefs; the next GPS update publishes. |
| `location:stop` | - | `{ ok }` | Deletes the live point, clears recipients, emits removal. |
| `marker:join` | `{ markerId }` | `{ ok }` | Validates marker exists; joins `marker:<id>`. |
| `marker:leave` | `{ markerId }` | `{ ok }` | Leaves marker room. |

## Privacy/authorization rules
- Never trust client-selected audience for delivery: updates are emitted according to the persisted `prefs.audience` after server-side checks.
- `selected` updates go only to `user:<id>` rooms of the stored recipient list; the recipient list is validated at preference-save time.
- `listVisible` filters by viewer role, sharer audience, active/approved account, stale cutoff (<60 seconds), and expiry.
- Disabled/pending accounts cannot maintain live sharing over sockets; a fresh DB check runs on connection.
- A server-side sweep runs every `STALE_SWEEP_MS` (default 30s). Points older than 60 seconds are deleted and `location:removed` is emitted to every client.
- Location payloads contain only live point fields needed for map display; no password/session/token data.
