# Integration Report

Author: Montaherul Islam (Lead + Integration)
Purpose: record every change made during the integration pass, including fixes
made inside other owners' modules. Nothing here was changed silently; each item
states the owner area, the reason, the scope, and how it was verified.

Branch/merge rules are in `docs/BRANCH_RULES.md`. The board is in
`docs/TASK_BOARD.md`.

## Why integration changes were needed

The repo had three failing tests, an immediate-activation registration flow, no
working `selected` audience, no pause/resume, a stale legacy `backend/` scaffold,
an unused SQLite driver, a fragmented front-end API base, and incomplete admin
APIs. The lead fixed the cross-cutting contract gaps so `main` could run end to
end without changing any owner's public contract.

## Summary of scope

`git diff --stat` at integration time: **45 files, +1318 / -410**, plus new
untracked files (migration, delivery helper, `config.js`, deploy configs, docs).

New files:
- `src/db/migrations/0005_approval_selected_audience.sql`
- `src/modules/locations/delivery.js`
- `public/js/config.js`
- `scripts/check-resources.js`
- `vercel.json`, `.env.production.example`, `deploy/iiuc-map.service`, `deploy/nginx.conf`
- docs: `MONTAHERUL_WORK_PLAN.md`, `TASK_BOARD.md`, `INTEGRATION_REPORT.md`,
  `DEMO_SCRIPT.md`, `RESOURCE_EVIDENCE.md`, `BRANCH_RULES.md`, `DEPLOYMENT.md`,
  `SPLIT_DEPLOYMENT.md`, `SCHEMA.md`, `GEOJSON.md`, `MAP_TILES.md`

## Changes by owner area

### Rakib — schema / auth / validation

| File | Change | Reason | Verification |
|---|---|---|---|
| `src/db/migrations/0005_approval_selected_audience.sql` | Added `approval_status`, `approved_at`, `approved_by`, `rejection_reason`; added `location_audience_members`; extended audience check | Registration approval and `selected` audience had no storage | `npm run migrate`; tests |
| `src/modules/auth/service.js` | Registration creates pending/inactive user; login refuses pending/rejected/disabled with specific codes; `/me` re-checks status | Plan requires approval before login | approval test, login refusal test |
| `src/modules/auth/routes.js` | Return `{ user, pending: true }` from register; no session on pending; structured refusal codes | Client needs to show pending state | register/login tests |
| `src/utils/validation.js` | Fixed `toLower()` validation bug | Broke the GPS coordinate validation test | 16/16 tests |

The public REST contract is unchanged except the documented register response
and auth error codes, both now in `docs/API.md`.

### Ibrahim — realtime / locations

| File | Change | Reason | Verification |
|---|---|---|---|
| `src/modules/locations/service.js` | Persist/validate `selectedUserIds`; pause/resume; 60s stale sweep; visibility filters (approved/active/non-stale/non-expired) | Core privacy contract was missing | selected-audience, pause/resume, stale-sweep tests |
| `src/modules/locations/delivery.js` (new) | Deliver broad audiences to `aud:*`; deliver `selected` only to `user:<id>` rooms; global removals | Never leak `selected` to a shared room | delivery room assertion in test |
| `src/modules/locations/routes.js` | Added `audience-candidates`, `pause`, `resume`, `status`; tightened update/prefs validation | REST surface for new behavior | tests + browser |
| `src/sockets/index.js` | Fresh DB auth on connect; personal rooms; selected delivery; pause/resume/stop; stale removal broadcast; throttle | Match frozen socket contract | socket-contract test + map page |

`docs/SOCKET_CONTRACT.md` was rewritten to match. There is intentionally **no**
`aud:selected` room.

### Sajid — admin

| File | Change | Reason | Verification |
|---|---|---|---|
| `src/modules/admin/service.js` | Implemented approval/reject, user list filters, last-admin guards, stats, settings, system-health, marker detail, locations aggregate; remove live point on disable/reject | Admin pages called APIs that did not exist | admin tests, browser check |
| `src/modules/admin/routes.js` | Normalized `/admin/users` to `{ items, total, limit, offset }`; added approve/reject/marker/system-health routes; audit hooks | Response shape mismatch caused a failing test | admin test |
| `public/pages/admin/users.html` | Approval status filter, approve/reject buttons, status badge | No approval UI existed | browser check |
| `src/server.js` (admin routes) | Serve real `public/pages/admin/<page>.html`; page navigations redirect unauthenticated users to `/login?reason=session` and non-admins to `/map` instead of returning JSON | All admin clean URLs previously served one page; HTML UX needed redirects | browser/HTTP check: `/admin/users` → 302 unauthenticated, 200 as admin |

### Jamiul — map page

| File | Change | Reason | Verification |
|---|---|---|---|
| `public/pages/map.html` | Selected-recipient picker; pause/resume buttons; status sync; dynamic socket client from runtime config | New privacy + realtime features needed UI | browser check |
| `public/pages/map.html` | `iiuc-api-base` meta + `config.js` load order | Split deployment support | browser check |

Tile behavior, layer toggles, 183-feature rendering, fallback, and retry were
**not** changed; the earlier Referer fix remains.

### Arfin — auth/role pages

| File | Change | Reason | Verification |
|---|---|---|---|
| `public/pages/register.html` | Show "pending approval" instead of redirect | Registration no longer activates | browser check |
| `public/pages/login.html` | Map refusal codes (pending/rejected/disabled) to messages | Clear user feedback | browser check |
| all `public/pages/*.html` | Load `config.js` before `app.js`; `iiuc-api-base` meta | Runtime API base | browser check |

### Romen — deployment

| File | Change | Reason |
|---|---|---|
| `public/js/config.js` (new) | Runtime API/socket base from meta/global | Split deployment |
| `public/js/app.js` | `apiUrl()`, cross-origin `credentials: 'include'`, socket URL | Split deployment |
| `vercel.json` (new) | Static `public/` output, clean-URL rewrites, no-store config.js, Referrer policy | Vercel static frontend |
| `.env.production.example` (new) | Placeholder production env | Safe handoff |
| `deploy/iiuc-map.service`, `deploy/nginx.conf` (new) | systemd + TLS reverse proxy | Auto-restart/host runbook |
| `src/server.js`, `src/config/env.js` | CORS allowlist, `${CORS_ORIGINS}`, `SameSite`/`Secure`/`Trust proxy`, admin routing, stale sweep | Cross-site session + ops |

### Montaherul — lead / repo hygiene / contracts / tests

- Removed legacy `backend/`; removed unused `better-sqlite3`.
- Updated `.gitignore`, `.env.example`, `package.json` (`check:resources`, lint).
- Wrote/updated `README.md`, `API.md`, `SOCKET_CONTRACT.md`, `SCHEMA.md`,
  `GEOJSON.md`, `MAP_TILES.md`, `DEPLOYMENT.md`, `SPLIT_DEPLOYMENT.md`,
  `BRANCH_RULES.md`, `KNOWN_LIMITATIONS.md`, `MONTAHERUL_WORK_PLAN.md`,
  `TASK_BOARD.md`, `DEMO_SCRIPT.md`, `RESOURCE_EVIDENCE.md`.
- Expanded `tests/run.js` from 12 to 16 tests.
- Created local integration branches for all eight owner names.

## Contract impact (announced, not silent)

- `POST /auth/register` now returns `{ user, pending: true }` and creates no session.
- Auth failures can return `REGISTRATION_PENDING`, `REGISTRATION_REJECTED`,
  `ACCOUNT_DISABLED`, `REG_DISABLED`.
- New location endpoints: `audience-candidates`, `pause`, `resume`, `status`.
- Admin `/users` list shape normalized; approve/reject and marker/system-health
  routes added.
- Socket `selected` delivery uses `user:<id>` rooms; no `aud:selected`.

All of the above are reflected in the docs in the same integration pass.

## Verification

- `npm run lint` — passes.
- `npm test` — **16/16 passed** (approval, selected privacy/delivery, pause/resume, stale sweep included).
- `npm run check:resources` — `database: ok`, 183 campus locations.
- Browser: 183 campus features; tiles requested with Referer; admin pages and
  approval flow load.

## Not done (honest status)

- No remote push, PR, or GitHub review history: requires credentials/human action.
- No real Vercel/shared-server deployment or systemd memory measurement.
- Admin map-click picker, boundary editor, reports/notices, advanced search remain
  open (see `docs/TASK_BOARD.md`).
