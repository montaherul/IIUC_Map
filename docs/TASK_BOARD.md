# Task Board — IIUC Live Campus Map

Owner of the board: Montaherul Islam (Lead + Integration).
Source: `iiuc-live-campus-map-team-plan.pdf` + repo audit.
Status legend: `DONE` implemented and verified in repo · `PARTIAL` some of the
scope exists · `OPEN` not built · `EXTERNAL` needs credentials/human action.

## Owners and branches

| Branch | Owner | Area |
|---|---|---|
| `montaherul` | Montaherul | Lead, contract, integration, deployment, report |
| `rakib` | Rakib | Schema, auth, approval, API/role tests, health, backup |
| `ibrahim` | Ibrahim | Socket contract, audience rooms, pause/resume, expiry, privacy |
| `jamiul` | Jamiul | Map page, layers, search, distance, mobile, tile fallback |
| `arfin` | Arfin | Student/teacher pages, audience picker, favourites, recents, i18n |
| `sajid` | Sajid | Admin approval UI, map picker, boundary editor, reports, notices, logs |
| `deep` | Deep | Verified campus data, enrichment, provenance, QR links |
| `romen` | Romen | Vercel + backend deployment, test evidence, setup guide |

Rules live in `docs/BRANCH_RULES.md`. Only the lead merges to `main`.

## P0 — integration blockers

| # | Task | Owner | Depends on | Status | Definition of done |
|---|---|---|---|---|---|
| P0-1 | Freeze REST/Socket/schema/GeoJSON contract | Montaherul | code audit | DONE | `docs/API.md`, `SOCKET_CONTRACT.md`, `SCHEMA.md`, `GEOJSON.md` match code |
| P0-2 | Registration pending → admin approval → login | Rakib / Sajid | schema migration | DONE | pending user blocked; approve/reject audited; tests pass |
| P0-3 | `selected` audience privacy | Ibrahim | approval, recipients table | DONE | only named users receive the point; privacy test passes |
| P0-4 | Pause/resume + 60s stale sweep | Ibrahim | location service | DONE | point removed on pause/stale, restored on resume; tests pass |
| P0-5 | Fix 3 failing tests | Montaherul | P0-2/3/4 | DONE | `npm test` is 16/16 |
| P0-6 | Split deployment config | Romen / Montaherul | CORS/cookies | DONE | `config.js`, meta base, `vercel.json`, cross-site cookies verified locally |
| P0-7 | Repo hygiene | Montaherul | audit | DONE | `backend/` removed, `better-sqlite3` removed, one runtime |
| P0-8 | Admin map picker + boundary editor | Sajid | campus API | OPEN | admin clicks map to place/edit boundary GeoJSON, audited |
| P0-9 | Branch/PR discipline | Montaherul | GitHub access | EXTERNAL | remote branches, PRs, reviewed merges on GitHub |

## P1 — demo credibility

| # | Task | Owner | Status | DoD |
|---|---|---|---|---|
| P1-1 | Client-side search, fly-to, detail card | Jamiul | PARTIAL | search filters 183 features and flies to result; `/map3d` now provides public search/fly-to/detail over the GeoJSON snapshot |
| P1-2 | Marker clustering at low zoom | Jamiul | OPEN | clusters render, expand on click |
| P1-3 | Distance/direction/walking + nearby | Jamiul | OPEN | distance and nearby list correct |
| P1-4 | Mobile bottom sheet | Jamiul / Arfin | OPEN | usable layout on phone widths |
| P1-5 | Role dashboards (student/teacher) | Arfin | PARTIAL | role-specific landing content |
| P1-6 | Audience picker incl. selected users | Arfin / Ibrahim | DONE | map page picker persists named users |
| P1-7 | Favourites/recents/i18n | Arfin | OPEN | persisted favourites, English/Bengali toggle |
| P1-8 | Admin approval/moderation/notices/reports | Sajid | PARTIAL | approve done; notices/reports open |
| P1-9 | Verified/enriched data + QR links | Deep | PARTIAL | provenance + enrichment validated |
| P1-10 | Deployment runbook (systemd/Nginx/Vercel) | Romen / Montaherul | DONE | `docs/DEPLOYMENT.md`, `SPLIT_DEPLOYMENT.md`, `deploy/*` |
| P1-11 | Tile QA + docs | Jamiul / Montaherul | DONE | `docs/MAP_TILES.md`, 403 root cause, fallback verified |
| P1-12 | MapLibre 3D foundation (plan sprint 1) | Montaherul | PARTIAL | `/map3d` + `/explore` serve a MapLibre view with OSM tiles, 2D/3D toggle (estimated 9 m extrusions), layer toggles, search, feature details, and public `/api/v1/map/*` GeoJSON APIs; browser smoke verified, full UI polish/mobile audit still open |

## P2 — polish

| # | Task | Owner | Status |
|---|---|---|---|
| P2-1 | Accessibility pass | Arfin | OPEN |
| P2-2 | Loading/empty/error states everywhere | all | PARTIAL |
| P2-3 | Documentation polish | Montaherul | PARTIAL |
| P2-4 | Performance tuning under 0.5 core | Romen | EXTERNAL |

## Cross-cutting acceptance (every task)

- [ ] Server-side authorization on every protected action.
- [ ] Real API/socket call, no placeholder data, no dead buttons.
- [ ] Schema change via migration, never hand-edited.
- [ ] Audit entry for admin actions.
- [ ] Tests updated; `npm run lint` and `npm test` pass.
- [ ] No secrets, `.env`, or DB files committed.
- [ ] UI has loading, empty, error, and refusal states.
- [ ] Contract docs updated same day if behavior changed.

## Current integration evidence

- `npm test` → **16/16 passed**.
- `npm run lint` → passes.
- `npm run check:resources` → `database: ok`, 183 campus locations.
- Browser: 183 campus features render; tile requests carry Referer.
- Working tree is uncommitted on `main`; no remote push/PR yet (external).
