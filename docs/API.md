# API Documentation

Base URL: `http://<host>:<port>/api/v1` (default local `http://localhost:3000/api/v1`).
In a split deployment the base host is the API server (for example `https://api.example.com/api/v1`); the browser origin is configured with `public/js/config.js` or a `iiuc-api-base` meta tag.

## Conventions
- Auth: HTTP-only session cookie (`connect.sid` by default, configurable with `SESSION_COOKIE_NAME`).
- Mutations: include `X-Requested-With: fetch`. JSON bodies use `Content-Type: application/json`.
- CORS: only origins in `CORS_ORIGIN`/`CORS_ORIGINS` receive CORS headers. Cross-site cookies require `COOKIE_SAMESITE=none` and HTTPS (`COOKIE_SECURE=1`).
- Success: `{ "ok": true, "data": ... }`.
- Failure: `{ "ok": false, "error": { "code": "...", "message": "...", "details?": ... } }`.
- Common codes: `UNAUTHORIZED` (401), `FORBIDDEN` (403), `VALIDATION` (400), `NOT_FOUND` (404), `CONFLICT` (409), `CSRF` (403), `RATE_LIMITED` (429).
- Auth-specific codes: `INVALID_CREDENTIALS`, `REGISTRATION_PENDING`, `REGISTRATION_REJECTED`, `ACCOUNT_DISABLED`, `REG_DISABLED`.

## Public / utility
| Method | Path | Auth | Description |
|---|---|---|---|
| GET | `/health` | no | Service health/time. |
| GET | `/config/public` | no | App name, registration flag, feature flags (`registrationApproval`, `selectedAudience`, `pauseResume`, `staleAfterMs`, `map3d`, `mapSearch`), and compliant tile provider config. |

## Auth
| Method | Path | Auth | Body | Notes |
|---|---|---|---|---|
| POST | `/auth/register` | no | `{ email, password, displayName, role?, termsAccepted, studentId? }` | `role` allowed: `student`/`teacher`. Requires `REGISTRATION_ENABLED=1` and terms consent. Creates a **pending, inactive** account and returns `{ user, pending: true }`. No session is created. |
| POST | `/auth/login` | no | `{ email, password }` | Generic invalid-credentials response. Pending/rejected/disabled accounts are refused with the specific code above. |
| POST | `/auth/logout` | yes | - | Destroys session and clears the configured cookie. |
| GET | `/auth/me` | yes | - | Current session user: `id,email,display_name,role,is_active,approval_status`. Re-checks active/approved status; a stale session is destroyed. |

## Campus / map
| Method | Path | Auth | Notes |
|---|---|---|---|
| GET | `/map/config` | no | Public MapLibre explorer config: center/zoom/bounds, tile providers, and GeoJSON metadata (source, license, counts, height mode). |
| GET | `/map/geojson` | no | Public campus GeoJSON FeatureCollection + metadata. Source is `data/iiuc-campus.geojson` (OpenStreetMap-derived, ODbL). |
| GET | `/map/search?q=` | no | Public campus feature search. Query: `q` (required for results), optional `limit` (max 50). |
| GET | `/campus` | yes | List active campus locations. Query: `q`, `categoryId`, `verifiedOnly`, `limit` (max 500), `offset`. |
| POST | `/campus` | admin | Create campus location: `name, latitude, longitude, description?, categoryId?, source?, verifiedAt?, isVerified?, isActive?`. Audited. |
| PATCH | `/campus/:id` | admin | Update fields. Audited. |
| DELETE | `/campus/:id` | admin | Soft-deactivates (`is_active=0`). Audited. |

## Categories
| Method | Path | Auth | Notes |
|---|---|---|---|
| GET | `/categories` | yes | Query `kind=campus\|marker`. Returns active categories. |
| POST | `/categories` | admin | `{ name, kind }`. |
| PATCH | `/categories/:id` | admin | Update name/kind/icon/colour/sortOrder/isActive. |
| DELETE | `/categories/:id` | admin | Soft-deactivates and reassigns dependent rows where supported. |

## Markers
| Method | Path | Auth | Notes |
|---|---|---|---|
| GET | `/markers` | yes | Query: `q`, `categoryId`, `owner`, `limit`, `offset`. |
| POST | `/markers` | yes | `{ title, latitude, longitude, description?, categoryId? }`. Owner set to current user. Emits `marker:created`. |
| PATCH | `/markers/:id` | owner/admin | Partial update. Emits `marker:updated`. |
| DELETE | `/markers/:id` | owner/admin | Soft-deactivates. Emits `marker:deleted`. |

## Live location / GPS
| Method | Path | Auth | Body/notes |
|---|---|---|---|
| GET | `/location/prefs` | yes | Persisted sharing preferences plus `selectedUserIds` and `paused`. |
| POST | `/location/prefs` | yes | `{ isSharing, audience, expiresAt?\|durationMinutes?, selectedUserIds? }`. Audiences: `none, students, teachers, all_authenticated, campus, selected`. |
| GET | `/location/status` | yes | `{ prefs, location, staleAfterMs }`; location is `null` when stale. |
| GET | `/location/audience-candidates` | yes | Approved, active users the caller may name for `selected` sharing. |
| POST | `/location/update` | yes | `{ latitude, longitude, accuracy? }`. Requires sharing enabled and not expired; validates coordinates. Server-throttled to 1 update/second. Emits audience-filtered `location:updated`. |
| POST | `/location/pause` | yes | Removes the live point, keeps the chosen audience, emits `location:removed` with reason `paused`. |
| POST | `/location/resume` | yes | Re-enables sharing, optionally with `{ audience?, durationMinutes?, selectedUserIds? }`. Next GPS update publishes. |
| POST | `/location/stop` | yes | Stops sharing, deletes live point, clears recipients, emits `location:removed`. |
| GET | `/location/visible` | yes | Live points visible to current viewer based on role, audience, active/approved user, non-stale (<60s), and non-expired. |

### Selected audience
- `selected` is delivered only to the personal socket rooms (`user:<id>`) of explicitly named users.
- The server validates each named user exists, is active, is approved, and is not the sharer.
- Recipient lists are cleared when sharing stops or switches away from `selected`, so returning to `selected` requires naming recipients again.
- The client cannot pick the delivery target at update time; the server always uses persisted preferences.

## Admin (role = admin)
| Method | Path | Description |
|---|---|---|
| GET | `/admin/stats` | `{ stats: { users, activeUsers, pendingUsers, campusLocations, markers, liveSharing, sharingEnabled, auditLogs, categories, usersByRole, socketClients, generatedAt } }`. No GPS coordinates. |
| GET | `/admin/users` | Query `q, role, active, status, limit, offset`. Returns `{ items, total, limit, offset }`; each item includes `approval_status`, `approved_at`, `approved_by`, `rejection_reason`. |
| POST | `/admin/users` | Create an already-approved active user: `{ email, password, displayName, role }`. |
| GET | `/admin/users/:id` | User detail. |
| PATCH | `/admin/users/:id` | `{ role }`, `{ isActive }`, or `{ displayName, email }`. Cannot disable/demote own admin account; last-admin guards apply. Disabling removes the live point and is audited. |
| POST | `/admin/users/:id/approve` | Approves a pending registration (`approval_status=approved`, active). Audited. |
| POST | `/admin/users/:id/reject` | `{ reason? }`. Marks rejected, disables the account, removes live data. Audited. |
| DELETE | `/admin/users/:id` | Deactivates the account (soft delete). |
| POST | `/admin/users/:id/password-reset` | Returns a one-time temporary password (`tempPassword`). Audited; password never logged. |
| GET/POST/PATCH/DELETE | `/admin/campus` | Admin campus management (includes inactive via query where supported). |
| GET | `/admin/markers` | Query `q, categoryId, active, limit, offset`. Returns `{ markers: { items, total, limit, offset } }` for the legacy admin page. |
| GET | `/admin/markers/:id` | Marker detail. |
| PATCH | `/admin/markers/:id` | Update any marker, including `isActive`. |
| DELETE | `/admin/markers/:id` | Deactivate (`?active=1` reactivates). |
| GET/POST/PATCH/DELETE | `/admin/categories` | Category management. |
| GET | `/admin/locations` | Aggregate-only live-location statistics (`totalUsers`, `activeUsers`, `sharingUsers`, `notSharingUsers`, `livePoints`, `stalePoints`, `expiredPoints`, `byAudience`, `byRole`, `staleAfterMs`, `generatedAt`). |
| GET | `/admin/locations/:userId?reason=` | Individual lookup. `reason` is required and audited; returns `{ item: { user, prefs, location, lookedUpAt } }`. |
| GET | `/admin/settings` | All settings as `{ settings: { key: value } }`. |
| GET | `/admin/settings/:key` | One setting as `{ setting: { key, value } }`. |
| PUT | `/admin/settings/:key` | `{ value }`. Returns `{ setting: { key, value } }`. Audited. |
| GET | `/admin/system-health` | `{ health: { status, db:{status,latencyMs}, socket:{status,clients}, uptimeSeconds, version, lastBackup, checkedAt, memory, databaseSizeBytes } }`. |
| GET | `/admin/audit` | Audit log list. Query `limit, offset, actorUserId, action, targetType, q`. |
| GET | `/audit` | Same admin-audited log surface (admin only). |

## Validation highlights
- Coordinates: latitude `[-90,90]`, longitude `[-180,180]`; accuracy bounded by `LIMITS.accuracyMaxMeters`.
- Email normalized/lowercased; password min length 8.
- Expiry is bounded (default maximum 24 hours) and server-generated timestamps are authoritative.
- Live updates require explicit sharing prefs; points older than 60 seconds are stale and purged by a background sweep.
- Admin actions affecting users/campus/categories/markers/settings and location lookups are written to `audit_logs` (no passwords, cookies, tokens, or raw coordinates).
